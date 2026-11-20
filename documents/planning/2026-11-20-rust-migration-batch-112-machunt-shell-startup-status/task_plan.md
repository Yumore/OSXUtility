# Rust Migration Batch 112: Machunt Shell Startup Status

## Goal

Represent Machunt section 13 shell-startup coverage as CLEAR, REVIEW, or INCOMPLETE without changing the existing suspicious-pattern scoring or exposing startup-file contents.

## Next Step

Stage the reviewed Batch 112 implementation and documentation, commit, push, and verify synchronization.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Verify the section 13 source paths and suspicious-command matching behavior.
- [x] Confirm the current Rust collector silently treats missing HOME and metadata errors as empty coverage.
- [x] Confirm the CLI already renders structured check statuses in text and HTML.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Treat absent startup files as expected, but metadata/read failures, missing HOME, malformed UTF-8, and size caps as incomplete coverage.
- [x] Preserve suspicious matches and existing per-file scoring even when coverage is incomplete.
- [x] Keep file contents and the Material/shared export schema unchanged.
- **Status:** complete

### Phase 3: Implementation

- [x] Add structured shell-startup status and conservative coverage reporting.
- [x] Keep the scan bounded to the existing seven startup-file paths and 1 MiB per file.
- [x] Add migration planning and findings records.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run scoped Rustfmt, `git diff --check`, and planning validation.
- [x] Run locked offline macOS host Cargo check after confirming no build is active.
- [x] Independently review behavior and document unperformed test/runtime checks.
- **Status:** complete

### Phase 5: Delivery

- [ ] Stage only reviewed Batch 112 files, commit, push, and verify remote synchronization.
- [ ] Preserve the unrelated `release_package.rs` modification.
- **Status:** pending

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Continue checking `/etc/zshrc` and `/etc/profile` when HOME is unavailable, while marking coverage incomplete. | System-wide evidence remains useful, but the user-specific file set cannot be claimed complete. |
| Treat invalid UTF-8 as incomplete and still scan its lossy text for known patterns. | Preserve readable suspicious evidence without claiming a complete text interpretation. |
| Keep source matching and scoring rules unchanged. | This batch fixes coverage reporting rather than changing threat classification. |

## Review

- Missing HOME marks coverage incomplete, while the two system-wide files are still checked.
- `NotFound` and non-files preserve the source's skip behavior; other metadata errors, open/read errors, files larger than 1 MiB, and invalid UTF-8 mark coverage incomplete.
- Readable suspicious text is still matched after partial reads or lossy decoding, and each matched file retains the original 4-point score change.
- The existing CLI text/HTML renderer receives one section status; file contents and the shared Material/export schema are unchanged.
- Tests, live scans, GUI, and Windows/Linux target/runtime checks were not performed.

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
