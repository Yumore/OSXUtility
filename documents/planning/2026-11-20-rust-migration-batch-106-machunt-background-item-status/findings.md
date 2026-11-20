# Findings & Decisions

## Requirements
- Reproduce the standalone Machunt background-items section's positive empty-result status in Rust without claiming success when collection was unavailable, failed, malformed, or unrecognized.
- Preserve the current 8-second timeout, 2 MiB output cap, per-item findings, and shared Material/export behavior.
- Keep `OSXUtility/Resources/machunt.sh` and its MIT notice until full feature parity and reachability review justify cleanup.

## Research Findings
- Bash v2 section 3 runs `sfltool dumpbtm` only when the command exists. Empty stdout prints `no registered background items returned`; non-empty stdout prints selected fields and records every non-empty `Name:` as a low-severity informational item.
- Rust `background_items::scan` already uses a bounded 8-second/2 MiB command helper and emits a finding per `Name:` line, but currently silently returns an empty report if `sfltool` is unavailable, ignores a nonzero exit status, and emits no section status for successful empty output.
- `Report` already carries `CheckStatus` values and the standalone CLI renders them in text and HTML. `merge_native_report` merges these statuses. Shared Material export does not currently render them and is outside this batch.
- The process helper returns an error when the command times out or exceeds its output cap. On successful exit it exposes stdout and an explicit success flag; bounded non-empty output with no recognized `Name:` is not enough to assert a clean check.
- Parent worktree has a pre-existing, unrelated 6-line edit in `runtimes/app-integration/src/features/release/release_package.rs`; keep it out of this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Emit CLEAR only for successful empty stdout. | This is the exact explicit clean condition used by the shell section. |
| Emit REVIEW when one or more non-empty `Name:` entries are parsed. | Existing item findings already ask the user to review publisher and status. |
| Emit INCOMPLETE and a note for unavailable/failed commands, invalid UTF-8, or non-empty output with no recognized names. | These outcomes do not establish that the check completed with no items. |
| Keep current finding cap and score behavior unchanged. | This batch adds completion visibility without changing risk scoring or result retention. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The initial scoped `rustfmt --check` reported two formatting differences in the edited module. | Ran rustfmt on the edited file and re-ran the scoped format check successfully. |
| Existing HTML status rendering used the first status section as the heading for every status. | Group HTML cards by section, preserving each Machunt check's section identity. |

## Resources
- `OSXUtility/Resources/machunt.sh`, section 3
- `runtimes/app-unified/src/features/security/machunt_audit/background_items.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/planning/2026-11-20-rust-migration-batch-103-machunt-positive-checks/findings.md`
