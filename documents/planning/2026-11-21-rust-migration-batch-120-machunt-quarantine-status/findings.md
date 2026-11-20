# Findings & Decisions

## Requirements
- Match `OSXUtility/Resources/machunt.sh` section 16 by scanning the current user's Downloads and Desktop for recent executable/download candidates with `com.apple.quarantine` metadata.
- Distinguish complete clear scans, visible quarantine records, and incomplete coverage in the Rust Machunt report and standalone CLI.
- Keep quarantine metadata informational; retain current safety bounds and avoid broadening the scanner into app-integration mode without source parity evidence.

## Research Findings
- The legacy section 16 runs only when `APP_INTEGRATION=0`, scans `$HOME/Downloads` and `$HOME/Desktop` to max depth 2, filters modification time to the last 14 days and file names/extensions or executable mode, and reports files with `com.apple.quarantine` plus the source suffix. It does not score these records as threats.
- `runtimes/app-unified/src/features/security/machunt_audit/quarantined_downloads.rs` already implements a bounded native macOS xattr scan over the same two roots, 14-day window, depth, candidate extensions/executable mode, and source extraction. It currently returns findings/notes but no section 16 `CheckStatus`.
- Rust scan limits currently include 10 seconds, 10,000 entries, 4 KiB per xattr, and shared `MAX_FINDINGS`; safety-limit and metadata-inspection failures set `report.truncated` and emit notes.
- `machunt_audit::scan_macos` calls this collector only when `options.app_integration` is false. `merge_native_report` carries its findings, notes, truncation bit, and structured statuses into the common report; no native collector skip override can broaden section 16 into app-integration mode.
- The Material security action calls `machunt_audit::scan_with_options`, whose default `app_integration` flag is false; the new status is therefore present in the normal Material audit as well as the standalone CLI. CLI `--app-integration` keeps the collector disabled to match the shell.
- The standalone CLI renders structured check statuses in text and HTML, and refuses legacy JSON when a recorded check is incomplete. The Material security view renders report notes/findings but currently does not iterate `check_statuses`; its Machunt note helper already provides a tri-language path for static notes.
- Existing status outcome semantics are `CLEAR`, `REVIEW`, and `INCOMPLETE`. Material needs a localized section 16 status line so a complete empty scan is visible instead of being indistinguishable from an unreported scan.
- A missing `com.apple.quarantine` attribute (`ENOATTR`) is a normal no-hit result; an unsupported xattr filesystem (`ENOTSUP`/`EOPNOTSUPP`) or other xattr read failure cannot prove a clear scan and should mark coverage incomplete.
- Missing Downloads/Desktop directories can be skipped as absent locations, but a scan with no inspectable roots, a non-directory/symlink root, inaccessible metadata, unknown modification time, entry/time cap, oversized xattr, or finding cap must be INCOMPLETE. Valid findings remain in the report when any other item is incomplete.
- A complete scan with one or more quarantine records is REVIEW and has no score penalty. A complete scan with none is CLEAR. Incomplete takes precedence over REVIEW when the inventory is partial.
- Material will render the section 16 status with three language keys; existing scan notes continue to explain why coverage is incomplete. CLI text/HTML will use the shared English `CheckStatus` summary and JSON's existing incomplete gate.
- Independent review found Material's `report.truncated` label says “Only the first 300 mapped findings are shown,” although that flag also represents scanner safety-limit and metadata errors. The wording must be generalized before delivery so INCOMPLETE is not misattributed to a finding-count cap.
- A second review edge case was fixed: when `add_finding` reaches the 300-item cap, the first omitted item now emits one bounded note explaining that additional quarantine findings are hidden; subsequent omitted items only update the existing counter.
- The adjacent section 17 baseline collector already has a separate implementation and is not the target of Batch 120.
- Worktree state at discovery: `main` equals `origin/main`; the only pre-existing unstaged source change is a four-line `rustfmt` adjustment in `runtimes/app-integration/src/features/release/release_package.rs`, which is out of scope and must remain untouched.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Reuse `Report.check_statuses`, CLI status rendering, and add a narrowly filtered localized Material status row. | This avoids a new export schema and displays section 16 coverage without changing presentation of other uninstrumented checks. |
| Treat found quarantine metadata as REVIEW, no found entries after a complete scan as CLEAR, and any scan limits/read errors as INCOMPLETE. | A source marker is evidence for review, while unreadable or capped scans cannot claim a complete clean inventory. |
| Treat unsupported xattr access separately from a missing quarantine attribute. | `ENOATTR` means no marker on the file; `ENOTSUP` or `EOPNOTSUPP` means the filesystem cannot establish that fact. |
| Leave the scanner gated to the same non-app-integration scope as the shell source. | Feature parity should not silently change the app-integration audit surface. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The planning initializer creates files in its current directory and does not accept a target-root option. | Ran it from the task-ID directory under `documents/planning/`, keeping all planning files under the required documentation root. |
| The first attempted edit removed the initialized planning file instead of updating it. | Restored the five-phase structure and recorded the correction; validate the plan before implementation. |
| Initial import/UI helper patches used anchors that did not match the current source. | Re-read the exact source ranges and applied smaller file-specific patches. |
| Initial scoped rustfmt check found a tuple-match layout difference. | Applied scoped rustfmt and will rerun the check. |
| Attempted to reapply note-localization cases after they were already present. | Confirmed the diff contained the intended mappings; no source change was needed. |
| Cargo `check` does not support the Gradle `--no-parallel` option. | Use Cargo's supported `--jobs 6` setting for the offline host check. |
| A final phase-update patch used outdated plan text. | Re-read the current task plan and applied the phase transition with exact anchors. |
| A progress-file patch included a resource line that exists only in findings.md. | Split the updates and applied the resource correction to findings.md. |

## Resources
- `OSXUtility/Resources/machunt.sh`, sections 16 and 17.
- `runtimes/app-unified/src/features/security/machunt_audit/quarantined_downloads.rs`.
- `runtimes/app-unified/src/features/security/machunt_audit/baseline.rs`.
- `runtimes/app-unified/src/features/security/machunt_audit.rs` (module and scan integration).
