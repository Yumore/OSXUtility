# Findings & Decisions

## Requirements

- Check `/etc/crontab`, `/usr/lib/cron/tabs/*`, and `/var/at/tabs/*` using the existing 20-second and 1,000-entry limits.
- Check the root LoginHook and check the global LoginHook only when running as root.
- Check `/etc/emond.d/rules` for the first entry whose name does not contain `SampleRules`, preserving the 1,000-entry limit.
- Keep the existing finding titles, severity, paths, details, and score penalties: cron/at 4 each, LoginHook 30 each, emond 4 once.
- Do not expose user crontab contents, cron file contents, or `/etc/periodic` listings in app-integration JSON.

## Research Findings

- `persistence_misc.rs` previously treated all metadata failures as absence; cron and emond directory read failures/entry failures did not consistently affect status.
- LoginHook command absence, nonzero exit, and empty output were previously indistinguishable from a clean state.
- `CheckOutcome` and the standalone CLI text/HTML renderer already support section-level CLEAR, REVIEW, and INCOMPLETE statuses.
- The retained Machunt section 4 conditionally emits text-only user crontab, cron file contents, and periodic script listings. The app-integration boundary intentionally excludes those values.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Nonexistent optional paths and an explicitly absent LoginHook key are CLEAR. | These locations are optional and absence is expected. |
| Unexpected metadata, command, decoding, directory-read, and entry-read failures are INCOMPLETE. | Empty findings cannot prove coverage when an operation failed. |
| Keep evidence and penalties even if another query is incomplete. | The status describes coverage and does not erase observed persistence indicators. |
| Non-root scans mark the skipped global LoginHook scope INCOMPLETE. | Global coverage is privilege-gated by upstream behavior. |
| The emond section may stop after a non-sample rule is found. | One observed rule is sufficient to preserve the existing warning; any earlier read errors still take status precedence. |
| Generic text and HTML truncation notices mention both incomplete checks and finding display limits. | `Report::truncated` represents incomplete collection in addition to display caps, so export wording must not claim a display cap was always reached. |

## Validation Limits

- No tests or live `defaults`, cron, or emond scans are planned unless requested.
- The locked offline Cargo check covers the local macOS host configuration only; it does not validate GUI behavior or Windows/Linux builds/runs.
