# Rust Migration Batch 115: Machunt Account and Sudoers Status

## Goal

Represent Machunt section 18 local-account and sudoers coverage as CLEAR, REVIEW, or INCOMPLETE while retaining the original hidden-account/permissive-rule scoring and output privacy boundaries.

## Next Step

Batch 115 is complete; continue with the next verified Rust migration gap.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Compare Machunt section 18 behavior with the Rust local-account collector.
- [x] Confirm the CLI check-status renderer and current JSON/app privacy boundary.
- [x] Identify silent command, attribute, directory, and file failures.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Treat missing optional sudoers directory and missing optional `IsHidden` key as expected, but incomplete queries/attributes as incomplete coverage.
- [x] Keep admin-group membership and ordinary account listing as informational source data outside the app report.
- [x] Preserve hidden-account and sudoers scoring, limits, and non-root warning behavior.
- **Status:** complete

### Phase 3: Implementation

- [x] Add separate status records for hidden local accounts and sudoers drop-ins.
- [x] Preserve partial findings while reporting failed/unknown queries as incomplete.
- [x] Keep sudoers reads nonblocking and bounded, and record planning/ledger updates.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run scoped Rustfmt, `git diff --check`, and planning validation.
- [x] Run locked offline macOS host Cargo check after confirming no Cargo build is active.
- [x] Independently review command/attribute failures, missing optional keys, partial findings, privilege limits, and bounds.
- [x] Record tests and runtime checks not performed.
- **Status:** complete

### Phase 5: Delivery

- [x] Commit only Batch 115 source and documentation, push, and verify synchronization.
- [x] Preserve unrelated workspace modifications.
- **Status:** complete

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Treat `No such key` for optional `IsHidden` as absent, but other nonzero attribute queries as incomplete. | Hidden state is optional in the source behavior; an unrelated query failure must not be interpreted as a normal visible account. |
| Require recognized UID and shell values to classify a listed account. | Missing values cannot prove that the account has no suspicious hidden login state. |
| Keep non-root sudoers checks incomplete while preserving the existing 4-point warning. | The source explicitly asks the user to rerun with sudo, and no drop-in inspection occurs. |
| Do not expose account names, sudoers paths, membership lists, or file contents. | Preserve the existing count-only app report contract. |

## Review

- Failed user-list or attribute queries, malformed output, unrecognized required account attributes, sudoers directory/entry/file errors, and limits now produce INCOMPLETE status.
- A missing `IsHidden` key remains expected; evidence parsed from partial output still contributes the original hidden-account or permissive-rule penalty.
- Non-root runs retain the original 4-point sudoers-visibility warning and report that scope as incomplete.
- The source's 1,000-user, 1,000-file, 1 MiB-per-file, 45-second, 2-second command, and 256 KiB command-output bounds remain in place.
- Account names, group membership, sudoers paths, and file contents remain outside app report data; no shared export fields were added.
- Tests, live DSCL/sudoers scans, GUI, and Windows/Linux target/runtime validation were not performed.

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
