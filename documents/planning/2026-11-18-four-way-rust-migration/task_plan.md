# Task Plan: Four-Way Rust Migration Batch

## Goal

Complete and independently review the four requested Rust migration slices while preserving platform boundaries, compatibility, and explicit validation limits.

## Next Step

The four slices are committed, pushed, and recorded; resume the remaining project migration gaps in the next batch.

## Current Phase

Phase 5

## Phases

### Phase 1: Requirements & Discovery

- [x] Confirm the four work lanes and project-wide migration constraints
- [x] Inspect repository state, prior migration plan, and existing platform/package boundaries
- [x] Record requirements and current gaps in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Assign one migration lane to each of the four workers
- [x] Reuse existing Rust providers, settings contracts, localization, and license records
- [x] Keep legacy deletion gated on complete parity and reference review
- **Status:** complete

### Phase 3: Implementation

- [x] Align Defender maintenance CLI and PowerShell compatibility behavior
- [x] Apply upstream Kudu exclusions to POSIX scanning safely
- [x] Add the Linux portable archive packager and include validated resources and notices
- [x] Migrate Cleaner Plus stale registry-path copy behavior
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run targeted formatting, diff, hash, and locked Cargo checks
- [x] Independently review all changed files and platform-specific behavior
- [x] Record build, runtime, and test limitations without overstating coverage
- **Status:** complete

### Phase 5: Delivery

- [x] Update demand/log/planning records
- [x] Create one local commit containing only this migration batch
- [x] Push the commit and verify the remote head
- [x] Report the completed slices and remaining migration gaps
- **Status:** complete

## Key Questions

1. Do POSIX exclusions match the upstream settings contract? Yes; they use the shared settings schema and upstream case-insensitive path-prefix / `*.ext` semantics.
2. Does the Linux archive provide a complete native release pipeline? No; it packages a supplied Linux ELF and validated resources. Building the Linux binary and integrating a release workflow remain future work.
3. Can the PowerShell compatibility wrappers be removed now? No; repository and archived callers still reference them.

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Keep Defender PowerShell compatibility entry points | The Rust CLI owns behavior, but tests, release documentation, hashes, and archived callers still reference the wrappers. |
| Read the existing POSIX Kudu config without creating a second store | This preserves the upstream settings source and avoids divergent exclusions. |
| Skip recursive ClamAV when exclusions cannot be expressed | The filtered file-list path preserves exclusions and honestly reports reduced coverage. |
| Use a fixed `/opt/osxutility` Linux archive prefix | The desktop entry and resource discovery use a predictable install prefix; the README describes extraction and registration. |
| Retain old-language sources until parity and reachability reviews finish | The project-wide deletion request is conditional on all component migrations being complete. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Existing active planning pointer referenced a completed earlier batch | 1 | Created this batch under the required `documents/planning/` root and preserved previous plans. |
| A wide-width rustfmt check produced unrelated formatting churn; the optional `rustup` executable is not installed | 1 | Dropped the non-project width override, used the installed rustfmt with project defaults, and formatted only the two existing app-cli import lines flagged in the already-modified file. |

## Notes

- This batch does not complete the overall project migration.
- No tests were requested; do not add or run tests.
