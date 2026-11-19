# Task Plan: Rust Migration Batch 32 - Machunt Deep Unified-Log Triage

Use this file as the durable roadmap for Batch 32 and keep its phase markers current.

## Goal

Migrate Machunt's optional 12-hour macOS unified-log triage into the native Rust scanner and Material UI, preserving its read-only heuristic while bounding runtime, output, and displayed findings.

## Next Step

Update the existing demand/logger records, commit and push the reviewed feature, then begin the next migration slice.

## Current Phase

Phase 5

## Phases

Each phase tracks verifiable work with `pending`, `in_progress`, or `complete` status.

### Phase 1: Requirements & Discovery

- [x] Understand user intent and preserve the ongoing whole-project Rust migration goal.
- [x] Identify constraints: macOS only, read-only unified-log query, fixed 12-hour period, 30-second limit, capped output and 40 displayed findings.
- [x] Document the precise source contract and current Rust integration seam in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define a native bounded `/usr/bin/log show` invocation without shell pipelines or temporary files.
- [x] Integrate optional deep triage into the existing scan/report path while preserving `scan()` as the default API.
- [x] Document process-group timeout, output cap, partial result, and privacy behavior.
- **Status:** complete

### Phase 3: Implementation

- [x] Implement the bounded Rust unified-log query and heuristic filter.
- [x] Integrate the option into the existing Machunt UI and three-language translations.
- [x] Keep ordinary scans fast and retain the current default-disabled behavior.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Independently review timeout, output-drain, partial-result, privacy, and score/report behavior.
- [x] Run focused Rust formatting/static checks and an applicable locked/offline host Cargo check; do not run tests.
- [x] Separate host check evidence from macOS runtime/UI validation.
- **Status:** complete

### Phase 5: Delivery

- [x] Update the existing cross-platform demand/logger and Batch 32 planning records.
- [ ] Commit the feature, push under standing authorization, and verify remote/worktree state.
- [ ] Continue the next migration pass; the overall Rust migration remains open.
- **Status:** in_progress

## Key Questions

Key questions and current answers:

1. Should composite security audits include the slower deep log query? No; they keep the existing fast `scan()` default.
2. Should matching log lines enter persistent Activity history? No; only counts and scan summary may be persisted.

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Preserve `scan()` and add an explicit deep option for the individual Material action. | Composite audits and current callers must not incur a new 30-second scan. |
| Run `/usr/bin/log` with fixed argv and a dedicated process group. | Avoid shell parsing and allow the timeout path to kill the complete child process group. |
| Retain at most 1 MiB of stdout while continuing to drain it, with at most 40 report lines and 512 characters per line. | Bound memory and UI output without blocking the child on a full pipe. |
| Use one `info` finding and a 4-point total score penalty for matching lines. | Match the shell's single medium finding/penalty regardless of match count. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Invalid exploratory ripgrep expression | 1 | Replaced it with fixed-text queries; no files changed. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
