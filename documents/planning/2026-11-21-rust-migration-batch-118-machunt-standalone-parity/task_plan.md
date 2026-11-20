# Task Plan: Rust Migration Batch 118 Machunt Standalone Parity

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Ensure the standalone Machunt Bash-compatible JSON exporter is withheld whenever any recorded check is INCOMPLETE, while preserving its legacy schema and the text/HTML coverage report.

## Next Step

Continue with the next verified first-party Rust migration gap.

## Current Phase

Phase 5: Delivery

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Confirm the active migration goal, current branch, and protected working-tree changes
- [x] Compare documented shell workflows and actual Rust standalone CLI coverage
- [x] Record the verified JSON completeness gap and its compatibility boundary in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Select the JSON completeness gate using the current report/status call graph
- [x] Preserve the legacy JSON schema; withhold output when any recorded check is incomplete
- [x] Record decisions with rationale
- **Status:** complete

### Phase 3: Implementation

- [x] Gate Bash-compatible JSON on `CheckOutcome::Incomplete` while leaving text/HTML behavior unchanged
- [x] Update the migration ledger and planning records
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run focused formatting and static checks plus the locked offline macOS host Cargo check
- [x] Independently review parity, bounds, errors, and output compatibility
- [x] Record unrun runtime/platform validation limits
- **Status:** complete

### Phase 5: Delivery

- [x] Review only task-related staged changes and preserve unrelated user changes
- [x] Create one local commit, push under existing user authorization, and verify remote synchronization
- **Status:** complete

## Key Questions

1. Is the Bash-compatible JSON completeness gate missing recorded `INCOMPLETE` states? Yes; the guard currently checks only findings/truncation/deep-log fields.
2. Can this be fixed without schema changes? Yes; suppress JSON when a structured check is incomplete and keep details in text/HTML.
3. Does this authorize deleting the shell source? No; broader parity and source reachability review remain separate.

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Preserve the unrelated release packaging source edit. | It predates this batch and is outside the migration slice. |
| Keep the Machunt shell and MIT notice until parity is proven. | A partial CLI port does not justify source deletion. |
| Withhold legacy JSON when recorded coverage is incomplete. | Bash v2 JSON has no field for Rust check statuses, so exporting counts would imply unverified completeness. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Initial plan patch context mismatch | 1 | Re-read exact task-plan template and correct the phase checklist context. |
| Second plan patch context mismatch | 2 | Re-read exact findings template and switch to checked placeholder replacements. |
| Plan filler cleanup match mismatch | 1 | Read the exact initialized wording and match that line on retry. |
| CLI patch context mismatch | 1 | Switched to exact checked string replacements for the escaped help string and guard. |
| Progress table replacement mismatch | 1 | Re-read the generated table and update its explicit header/row instead of matching a stale placeholder. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
