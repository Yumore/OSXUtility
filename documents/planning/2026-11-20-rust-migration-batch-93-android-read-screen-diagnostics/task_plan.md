# Task Plan: Android read-screen troubleshooting diagnostics

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Port the Android CleanAD read-screen troubleshooting slice into Rust: classify the Rust UI-scan failure categories, offer localized recovery guidance, and add a serial-bound, read-only accessibility-service status probe capped at three seconds without exposing service names or changing settings.

## Next Step

Report the completed implementation, verification scope, device/platform limits, and commit recommendation to the parent agent. This task does not commit or push.

## Current Phase

Phase 5

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Confirm Batch 92 is pushed and the shared worktree is clean
- [x] Trace legacy Python troubleshooting behavior and current Rust UI-scan errors
- [x] Record requirements and scope in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Keep the check inside the explicitly selected Android session and share the task cancellation token
- [x] Enforce one three-second deadline across device-session lock wait and both secure-setting reads
- [x] Keep service identifiers out of domain/UI DTOs; validate component syntax before counting unique entries
- **Status:** complete

### Phase 3: Implementation

- [x] Add bounded core summary and parser
- [x] Add integration read-only probe and failure-category mapping
- [x] Add async Material result display, probe action, and three-language recovery copy
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run focused rustfmt and git diff checks
- [x] Run locked/offline macOS host app-unified cargo check
- [x] Independently review serial binding, timeout accounting, output validation, PII, and failure classification
- **Status:** complete

### Phase 5: Delivery

- [x] Report changed files, verification scope, and remaining device/platform limits to parent
- [x] Leave commit/push to parent; this task must not commit or push
- **Status:** complete

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. Can Rust expose an actionable error classification without showing raw ADB output? Yes: classify known stable Rust stages/messages into a bounded enum and keep unknown as generic.
2. Should the accessibility probe run automatically? No: expose it from the classified recovery card so the user explicitly triggers the additional read-only query.

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Keep output names out of the Rust summary and report only service count plus the global enabled flag. | Matches the privacy-minimized legacy behavior while avoiding disclosure of accessibility app identities. |
| Make the status query an explicit action in the recovery UI. | Prevents additional device reads from happening implicitly after a page scan fails. |
| Classify only stable Rust page-scan errors/stages; keep unknown failures generic. | Rust uses ADB `uiautomator dump`, not the legacy Python uiautomator2 exception path. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Invoked `check-complete.sh --help`; this helper has no help mode. | 1 | Read its command contract and use the explicit `--validate <path>` form. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
