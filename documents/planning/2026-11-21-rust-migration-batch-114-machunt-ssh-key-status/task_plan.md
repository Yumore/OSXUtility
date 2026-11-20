# Rust Migration Batch 114: Machunt SSH Key Coverage Status

## Goal

Report CLEAR, REVIEW, or INCOMPLETE for Machunt's authorized SSH-key checks while preserving the two checked paths, count-only privacy behavior, existing scoring, and 1 MiB file bound.

## Next Step

Stage only the reviewed Batch 114 implementation and documentation, commit, push, and verify synchronization.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Compare the retained section 19 readable-file behavior with the Rust scanner.
- [x] Confirm CLI status rendering and the existing report privacy boundary.
- [x] Confirm how HOME absence, unreadable files, and read limits are currently represented.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Treat absent authorized_keys paths as clear and unobservable required scopes as incomplete.
- [x] Preserve findings, score penalties, path duplication behavior, and count-only handling.
- [x] Keep key contents out of reports and Material/shared export schema.
- **Status:** complete

### Phase 3: Implementation

- [x] Add structured SSH-key coverage status and conservative failure notes.
- [x] Keep nonblocking file opens and the existing 1 MiB cap.
- [x] Record planning and migration-ledger updates.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run scoped Rustfmt, `git diff --check`, and planning validation.
- [x] Run locked offline macOS host Cargo check after confirming no build is active.
- [x] Independently review absence, unreadable paths, read errors, malformed UTF-8, caps, and scoring/privacy behavior.
- **Status:** complete

### Phase 5: Delivery

- [x] Commit only Batch 114 implementation and documentation, push, and verify synchronization.
- [x] Preserve unrelated workspace modifications.
- **Status:** complete

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Preserve both upstream paths even when HOME resolves to `/var/root`. | The current source loops both paths independently; deduplicating would change counts and scores. |
| Preserve observed key counts from partial readable data, but mark coverage incomplete. | Partial evidence remains useful without claiming a complete scan. |
| Do not include key contents or filenames in findings or notes. | The current product boundary exposes only that the files contain key entries. |

## Review

- Missing/empty HOME marks only the user-home scope unavailable; the root authorized_keys path is still checked.
- Missing paths remain clean; metadata, effective-readability, open/read, malformed UTF-8, and size-limit problems mark coverage incomplete.
- Existing 4-point per-file scoring and hidden finding counts are preserved, including duplicate paths when HOME is `/var/root`.
- No key content, path, or filename is added to findings or notes; no app-facing export schema fields were added.
- Tests, live key scans, GUI, and Windows/Linux target/runtime verification were not performed.

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
