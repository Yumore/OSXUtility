# Findings & Decisions

## Requirements
- Continue the user-authorized project-wide migration to Rust; current batch compares Cleaner Plus Toolbox behavior with the existing Rust Material panels.
- Preserve egui + Material, three UI languages, and Windows/macOS/Linux platform boundaries.
- Do not remove Python/upstream files until complete parity and source reachability checks pass.
- Do not add or run tests; perform code review and a host cargo check.

## Research Findings
- Batch 14 was pushed to `origin/main`; current clean `main` is `93cfe6de`.
- Tracked source counts at Batch 14 remained Swift 0, C# 0, Python 3, PowerShell 220, JS/TS 553, Rust 724, shell 4, cmd/batch 1. Counts describe files, not feature completion.
- Python `ToolboxPage` groups four concrete operations with distinct Rust counterparts: softlink management, cache preset migration, downloads review, and space usage.
- The source of truth is `scripts/cCleanerPlus/upstream/main.py`; no external AntiDefender checkout is available. Existing implementation candidates are `ccleaner_softlink_panel.rs`, `ccleaner_cache_migration_panel.rs`, `ccleaner_download_organizer_panel.rs`, and `ccleaner_space_usage_panel.rs`.
- Space usage parity review completed: the Python page scans top-level entries, applies the configured size threshold, sorts/caps to 200 results, reports root-relative percentages, and offers explicit recycle/permanent deletion. Rust exposes equivalent controls and results while adding stricter local-root, cancellation, scan-session/file identity revalidation, selection cap, and exact-phrase confirmation. No source change was necessary in this lane.
- Cache preset parity review found that Python automatically starts the cache-preset scan on first entry, while Rust previously waited for the manual rescan action. Rust now starts one lazy scan when the host is idle; migration safety and confirmation remain unchanged.
- Softlink parity review found the Rust Material page already has source/destination selection, preview, recommendation scan and cancellation, explicit migration confirmation, progress, history, and identity-checked undo. The only observed UI difference is history display order; both select the newest item. No source change was needed.
- Download organizer parity review found that Python scans every existing default Downloads/OneDrive root when the manual root field is blank, while Rust previously rejected blank input. Manual scans now use `provider.default_roots()` when blank; auto-entry remains constrained to one existing local root. The existing no-roots message is reused, and the scan note was updated in all three UI languages.
- Independent review caught a localization regression in the no-default-roots branch: the panel initially stored a Simplified Chinese literal even though `download_organizer_no_download_roots` has three translations. After the user chose to repair it, the branch now uses that key; the corrected result passed host cargo check.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
- Use disjoint source ownership per Rust panel; root integrates shared localization, navigation, documents, and delivery. | Four workers can review independently without conflicting on shared files. |
- Audit and repair only demonstrated parity gaps; leave upstream sources in place. | A page-level partial port does not prove the whole Python file is obsolete. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The planning skill initializer writes under `.planning/`, while project instructions require `documents/planning/`. | Initialize the plan, move its named directory into `documents/planning/`, remove the temporary pointer/root, and pin `documents/planning/.active_plan`. |

## Resources
-
