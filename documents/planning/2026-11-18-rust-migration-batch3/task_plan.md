# Task Plan: Rust Migration Batch 3

## Goal

Advance the project-wide Rust migration through four evidence-based slices: Linux YARA resource packaging, POSIX Kudu stage parity, Cleaner Plus Python behavior parity, and first-party PowerShell reachability/feature parity.

## Next Step

Continue the project-wide parity audit from the master plan: review remaining Kudu stages, Cleaner Plus Python workflows, and first-party PowerShell reachability; keep legacy source until the full cleanup gate passes.

## Current Phase

Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the active migration goal and current repository state
- [x] Read the previous migration plan and identify four remaining areas
- [x] Capture each lane's current evidence in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign three isolated worker lanes and one coordinator lane
- [x] Record acceptance criteria and shared-file boundaries
- **Status:** complete

### Phase 3: Implementation
- [x] Port confirmed live behavior into Rust or document why no replacement is needed
- [x] Preserve platform detection, egui Material UI, theme, localization, and feature contracts
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review diffs and residual parity/reachability gaps
- [x] Run static checks and applicable locked/offline target compilation; no tests unless requested
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand and logger records
- [x] Commit only reviewed changes and push under the user's standing authorization
- [x] Confirm remote head and clean worktree
- **Status:** complete

## Key Questions

1. What Linux YARA resource packaging path can safely reuse the existing manifest/license validation?
2. Which POSIX Kudu scan stages are still absent from the Rust implementation?
3. Which Cleaner Plus Python behaviors remain user-facing and not replaced by Rust?
4. Which first-party PowerShell modules are live and contain behavior not yet implemented in Rust?

## Outcomes

- Linux standalone YARA-X packaging was already implemented. Static review confirmed active-version, manifest provenance, MIT license, YARA-X engine version, compiled rules SHA-256, deserialization, and rule-count validation before packaging; the macOS packager has corresponding resource validation. No product changes were needed in this lane.
- POSIX Kudu upstream comparison found the missing macOS LaunchAgent/LaunchDaemon plist heuristic stage. Rust now consumes only safely read discovered `.plist` files, converts bounded input through `/usr/bin/plutil` with cancellation and time/output limits, matches the upstream issue threshold, registers findings against the scanned SHA-256, and localizes detection details and partial warnings in all three supported languages.
- Cleaner Plus now imports a selected rule-store pack on row double-click through the existing Rust provider flow.
- `ReportWriter.psm1` has no active release caller; active UI reporting is Rust. Rust report strings are recursively redacted, including Markdown data and the summary. No legacy PowerShell or Python files were deleted because broader migration gates remain open.
- `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false; this batch only closes one macOS POSIX stage.
- Feature and documentation commit `7a2b8d83d097bae6f1b6e43f28d10b20a3ee3455` was pushed to `origin/main`; remote `main` matched and the worktree was clean after verification.

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Keep each worker to a disjoint code area; the coordinator owns shared planning and project documents | Avoid concurrent edits to one shared worktree's project records. |
| Treat vendor/upstream and external gitlink sources separately from first-party migration | Preserve provenance and licensing boundaries; do not count third-party source as first-party Rust debt. |
| Delete legacy source only after replacement parity and all active/package references are verified | The requested end state includes both Rust parity and cleanup, but not premature removal. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Planning helper writes to its hard-coded `.planning/` root | Previous batch | Follow repository policy by keeping the initialized template structure under `documents/planning/`. |
| Cargo rejected the Gradle-only `--no-parallel` option | First macOS app check command | Reran `cargo check` with `--jobs 6`; it passed. |
| Initial plist scan compile found `extension()` called on a `Cow<str>` | First macOS app check | Evaluate the extension from `Path` before formatting the path; the locked offline check then passed. |
| Windows provider host check compiled Windows-only APIs and stopped on unrelated existing errors; Windows target stdlib is absent | Agent's `app-platform-windows` check | Reviewed the narrow change statically and retained the platform-specific validation limitation. |

## Notes

- Overall migration remains active after this batch.
- Distinguish static review, compilation, runtime, UI, and package validation.
