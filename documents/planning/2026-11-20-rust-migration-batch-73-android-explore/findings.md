# Findings & Decisions

## Requirements
- Add the existing Android CleanAD `adapt explore` workflow in Rust.
- Read device UI state and export model-specific switch labels/states to TSV without changing settings.
- Preserve standalone Python packaging until Rust parity and package coverage are verified.
- Do not add or run tests unless requested; distinguish compilation from live-device verification.

## Research Findings
- A completed audit agent reported that Python `run.py`/`adapt.py` expose live settings-page exploration, while Rust adaptation CLI supports drafting and validation but excludes live-device exploration.
- Current-tree verification refines that audit: Rust already has `android explore --serial`, but it reads only the currently visible hierarchy and emits a privacy-minimized JSON report with generated toggle IDs; it does not implement the Python `adapt explore` package discovery, navigation, screen/page labels, recovery flow, or human-editable six-column TSV.
- `AndroidModelExplorer::explore` currently filters visible in-screen switch-like nodes and intentionally omits UI text, resource IDs, package inventory, serials, and notification contents. Any full TSV port therefore needs a deliberate, user-selected local export path and must avoid logging the raw labels.
- `android explore --serial ... --output <JSON>` already creates a new bounded JSON file and reports only aggregate counts. `android adapt` currently accepts those JSON reports plus upstream TSV/manual bindings for draft generation, but its help explicitly says the `adapt explore` device workflow is not connected.
- `AndroidDeviceSession` has an explicit serial, cancellation and per-device exclusive lock; current public surface includes hierarchy reads only. The package-scoped UI automation helper can tap a revalidated clickable node and swipe, but no high-level package navigation/recovery API exists yet.
- Python `tool/explore.py` performs launch → find `我的`/`设置` → read switches → inspect up to 25 settings entries and 8 scroll pages each → bounded back/reopen recovery → stop app; it skips apparent consent pages and never toggles switches. It exports six TSV columns and leaves the final selection column blank for humans.
- Existing Rust UI hierarchy nodes include decoded text/description, package, bounds, check state, clickability, and parent indices. `AndroidPageIdentityProvider` revalidates exact visible titles and focused package/component before a click; `AndroidUiAutomation::tap` also waits for unlock, so the exploration adapter must avoid invoking it when the device is locked and must not assume a tap was safe solely because text matched.
- Android device commands already flow through `AndroidDeviceSession::run_shell_locked` and always bind its explicit serial. The new workflow can keep the device lock across navigation, use cancellation-aware session commands, and write only the user-visible TSV to a caller-selected local file; it must keep raw UI text out of console logs and the existing privacy-minimized JSON report.
- The audit reports Windows and macOS build scripts still package Python apps; these paths must be inspected before considering Python cleanup. These are inherited findings and require live verification in this batch.
- `runtimes/android-cleanad/AGENTS.md` requires every adb invocation to include `-s <serial>`, defines `adapt explore` as a read-only probe that writes a model-named TSV for human review, and prohibits changing device settings during this exploration step.
- The Android CleanAD domain docs and engineering notes require preserving bounded recovery and truthful failure reporting; device interaction must remain scoped to the selected package and should stop on navigation failure rather than infer a switch state.
- `runtimes/android-cleanad` is a separate nested Git repository recorded by the parent as gitlink `ed1cef11e955262caef20a4a90a7c7fe933f816c`; its tracked inventory is 158 Python files and 0 Rust files. Parent-repository counts do not include those nested files.
- The latest committed structural audit reports 38 diagnostic-only Android recipes, 301 unsupported steps, and 0 executable Rust actions.
- Batch 72 was pushed as `0ff3ca586aa79debbd0345ab22a8ae25036ba3ea`; `main` matched `origin/main` and the worktree was clean before starting this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Model ADB/device I/O behind a Rust boundary and keep the collector read-only. | Prevents workflow parsing from issuing accidental mutating actions and makes host behavior explicit. |
| Add a separate adaptation-exploration result/adapter instead of expanding `AndroidExplorationReport`. | The current JSON report intentionally excludes labels and package inventory; changing it would broaden data persistence beyond the new TSV operation. |
| Validate the page owner, exact visible entry, and non-toggle node before every navigation tap; skip ambiguous or foreign-owner states. | Prevents a similarly named row, switch, permission overlay, or newly focused app from receiving a tap. |
| Use a required/explicit local output path or create-new default filename and enforce row/byte limits before writing. | Preserves the human-review TSV workflow without overwriting existing files or silently writing unbounded device text. |
| Validate device-derived text and cap XML/output sizes before parsing or writing. | Device data is untrusted and may be unexpectedly large. |
| Leave Python sources and packaging untouched until parity is proven. | Deletion would remove standalone platform entry points before the Rust replacement is verified. |

## Batch 73 Implementation Evidence
- Added a separate `AndroidAdaptationExplorer` and report type; the existing privacy-minimized `AndroidExplorationReport` JSON remains unchanged.
- Added `android adapt explore --serial <SERIAL> [--package <PACKAGE> ...] [--output <TSV>]`. An explicit serial is required; device readiness and model properties are read through the serial-bound `AndroidDeviceSession`, without an unbound `adb devices` scan.
- The Rust walk discovers or validates at most 128 packages; if automatic discovery exceeds the limit it fails before starting any app rather than silently truncating. It reads up to 8 pages per settings screen, considers at most 25 settings entries, searches at most 3 scroll pages for each entry, sends at most 3 Back actions per return attempt, and allows at most 2 settings-home recoveries per app. A window/page ownership mismatch stops the package batch and marks the TSV summary as an early stop.
- Navigation actions recheck exact owner package/component and a unique visible page title under the session lock. Target controls and any clickable ancestors/descendants identified as switch-like are rejected. Consent/agreement pages are skipped; no setting is toggled and no permission/agreement is accepted.
- TSV output matches the six upstream columns, leaves the human-selection column blank, replaces control characters, caps each field at 4 KiB, caps rows at 20,000 and output at 1 MiB, and uses `create_new` so existing files are not overwritten. Raw labels are not printed or uploaded. The existing `AndroidExplorationReport` privacy boundary remains intact.
- The integration crate passed `cargo check --locked --offline --jobs 6 -p app-integration`. Focused Rust formatting and `git diff --check` passed. An `app-cli` package check on macOS cannot pass through its Windows-only platform crate; the local Rust installation has only `x86_64-apple-darwin`, so its Windows-target build remains unverified. No tests, Android device operations, GUI, release build, or Windows/Linux runtime validation were performed.
- The nested Python tree and packaging scripts remain. This batch adds a Rust CLI route but does not establish full Android feature or package parity; the current catalog still has 38 diagnostic-only recipes, 301 unsupported steps, and 0 executable Rust actions.

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `PWF_SKILL_DIR` was referenced in the same simple command as its inline assignment and expanded empty. | Retried the initializer using the absolute script path. |
| The first inline source-count snippet had a Python f-string quoting syntax error. | Re-ran the count with a simpler percent-format expression; tracked PowerShell extensions total 228 files. |
| The first planning-log update snippet had a Python string quoting syntax error. | Re-applying the documentation update with a patch. |

## Resources
- `documents/planning/2026-11-20-rust-migration-batch-73-android-explore/`
- Prior audit: `/root/legacy_gap_scan` (read-only finding; verify against current repository).
- `runtimes/android-cleanad/AGENTS.md`, `runtimes/android-cleanad/docs/agents/domain.md`, `runtimes/android-cleanad/CODING_STANDARDS.md`, `runtimes/android-cleanad/tool/explore.py`, `runtimes/android-cleanad/tool/adapt.py`.
