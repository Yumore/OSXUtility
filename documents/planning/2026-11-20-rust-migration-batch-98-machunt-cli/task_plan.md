# Task Plan: Batch 98 Rust Machunt CLI entry

## Goal
Add an explicit headless Machunt report mode to the existing unified executable, reusing its native scanner/exporters, writing timestamped text and optional JSON/HTML files only when the CLI mode is invoked, preserving all upstream CLI behavior, the ordinary GUI startup path, and MIT notice.

## Next Step
Commit the independently reviewed Batch 98 changes and push them with the explicitly requested migration code update.

## Current Phase
Phase 3

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Bash flags, default formats, output names, output destinations, and Desktop behavior
- [x] Confirm current Rust Report JSON schema contract and no schema changes
- [x] Inspect main dispatch, scanner/export modules, and MIT license packaging
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define explicit opt-in flag, supported options, file naming, collision behavior, and JSON compatibility statement
- [x] Limit changes to Machunt Rust and this Batch 98 planning folder
- **Status:** complete

### Phase 3: Implementation
- [x] Add a dedicated macOS-only headless CLI module using native scan/export functions
- [x] Add early `main()` dispatch only for explicit `--machunt-report`
- [x] Preserve collision-safe output and optional Desktop copies
- [x] Add CLI-only Bash v2 JSON field adapter without changing Material export
- [x] Omit legacy JSON with an explicit error when scan findings are incomplete/hidden/truncated
- [x] Match upstream v2.0.0 version identity and expose the upstream options in help
- [x] Implement `--redact` across CLI text, JSON, and HTML output
- [x] Preserve `--app-integration` Apple Events and baseline-write behavior
- [x] Map all 18 upstream `--native-*` switches to Rust collectors, active only with app integration
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused rustfmt on changed CLI modules; preserve unrelated formatting in `main.rs`
- [x] Run `git diff --check`
- [x] Run locked offline macOS host Cargo check after parent review fixes
- [x] Do not run tests
- **Status:** formatting, diff, and compile checks complete; tests not run

### Phase 5: Delivery
- [x] Parent independently reviews launch dispatch, output paths/collisions, upstream option mapping, JSON compatibility, and unchanged Material exporter
- [x] Report changed files and verification to parent
- [ ] Commit one local Batch 98 commit and push it to the requested remote
- **Status:** review complete; delivery in progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| `--machunt-report` is the only entry point into CLI mode | No args and all existing internal modes retain their current behavior; an explicit command prevents GUI startup from writing reports. |
| CLI `--json` uses a separate Bash v2 field adapter; Material keeps Rust schema v1 | Standalone CLI consumers expect the Bash keys and finding shape; the app exporter remains unchanged. Rust severity/category/title/detail mappings and score semantics are disclosed. |
| Do not emit legacy JSON when findings are hidden or truncated | The old schema has no completeness field and requires complete counts; partial totals would misrepresent the scan. |
| Create outputs with exclusive create and refuse collisions | Avoid truncating or overwriting user files with timestamp-based names. |

## Parent Review Follow-up
- The review confirmed opt-in GUI routing, exclusive no-follow output creation, the Bash v2 JSON key/finding shape, and refusal to write incomplete JSON.
- The review found missing upstream option behavior: version/help text, redaction, app-integration mode, and 18 host-delegation flags. Do not treat this batch as complete until these are mapped to the Rust scanner.
- Follow-up implementation now maps all flagged collectors, skips the baseline collector in app-integration mode (which also avoids its Apple Events call), and records integration skips in the always-generated text report. The Bash v2 JSON schema has no field for skipped-check notes; help directs JSON users to the text report.
- Parent review correction: `network_settings` (DNS/proxy) is now always skipped in app-integration mode; `--native-hosts-mappings` controls only `hosts_mappings`. With `--redact`, returned errors and direct diagnostics are sanitized, while parse/identity failures without a safe token set hide details.

## Errors Encountered
| Error | Resolution |
|-------|------------|
| A plan update used stale context from the project-wide plan and did not apply. | Re-read the selected Batch 98 plan and prepare a narrower patch; the failed patch changed no files. |
