# Rust Migration Batch 113: Machunt Persistence Coverage Status

## Goal

Give Machunt section 4 truthful CLEAR, REVIEW, or INCOMPLETE status for cron/at paths, LoginHook preferences, and emond rules while preserving findings, score penalties, bounded scanning, and the app report privacy boundary.

## Next Step

Stage only the reviewed Batch 113 implementation and documentation, commit, push, and verify synchronization.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Compare section 4 of the retained Machunt source with the Rust collector.
- [x] Confirm the CLI already renders structured section statuses.
- [x] Reconfirm that user crontab text, cron file contents, and `/etc/periodic` listings remain excluded from app-integration JSON.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Treat expected missing paths and absent LoginHook keys as clear, while reporting query/metadata/iteration errors as incomplete.
- [x] Keep observed findings and their existing score penalties when coverage is partial.
- [x] Mark the global LoginHook scope incomplete when skipped without root privileges.
- [x] Keep status additions in the standalone CLI status collection without expanding app-visible report data.
- **Status:** complete

### Phase 3: Implementation

- [x] Add structured statuses for cron/at, LoginHook, and emond checks.
- [x] Propagate metadata, command, directory enumeration, and limit failures into incomplete coverage notes.
- [x] Preserve existing finding details, scoring, bounds, and privacy scope.
- [x] Record planning and migration-ledger updates.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run scoped Rustfmt, `git diff --check`, and planning validation.
- [x] Run locked offline macOS host Cargo check after confirming no Cargo build is active.
- [x] Independently review missing-path, permission, command failure, finding preservation, limit, and app privacy cases.
- [x] Record checks not performed and their limits.
- **Status:** complete

### Phase 5: Delivery

- [x] Stage only Batch 113 implementation and documentation files, commit, push, and verify remote synchronization.
- [x] Preserve the unrelated `release_package.rs` modification.
- **Status:** complete

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Treat `NotFound` and a defaults error explicitly stating the LoginHook key does not exist as expected absence. | These are normal clean-state results for optional persistence locations; other query failures must not become CLEAR. |
| Preserve readable LoginHook output as a finding even when the command also fails. | Partial evidence remains actionable, while the status can still report incomplete coverage. |
| Mark a non-root global LoginHook scope as incomplete. | The retained source checks it only as root, so a non-root scan cannot claim complete global coverage. |
| Keep user crontab contents, cron file contents, and `/etc/periodic` file listing outside the app report contract. | Existing product documentation intentionally limits app-integration JSON to path-level findings. |

## Review

- Existing finding paths, descriptions, severity, and score penalties remain intact; query failures do not erase observed findings.
- Missing optional cron/emond paths and an explicitly absent LoginHook key are CLEAR; unexpected query, metadata, directory, entry, decode, and scan-limit failures are INCOMPLETE.
- A non-root scan explicitly reports the intentionally skipped global LoginHook scope as incomplete.
- The user crontab, cron file contents, and periodic listing remain outside app-integration data. Generic text/HTML truncation notices now acknowledge either incomplete checks or display-limit omissions.
- No GUI, live macOS persistence scan, standalone CLI execution, tests, or Windows/Linux target/runtime verification was performed.

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Planning validation rejected the phrase `in progress` as a native phase status. | First validation attempt | Changed the native status value to `in_progress`; planning validation then passed. |
