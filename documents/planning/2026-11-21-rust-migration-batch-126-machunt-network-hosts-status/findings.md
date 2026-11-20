# Findings & Decisions

## Requirements
- Report CLEAR, REVIEW, or INCOMPLETE coverage for Machunt section 9 Hosts, DNS, and proxy inventories.
- Preserve current read-only behavior, Hosts matching rules, finding details, and four-point penalty per custom mapping.
- Preserve existing DNS/proxy parsing, output bounds, notes, and Material tri-language behavior.
- Keep `OSXUtility/Resources/machunt.sh` and its MIT notice until whole-script parity and reachability review are complete.

## Research Findings
- Legacy Machunt section 9 checks non-default `/etc/hosts` mappings outside the managed GitHub block, then reports `scutil --dns` nameserver rows and `scutil --proxy` matches. DNS/proxy values are informational review data and do not change the score.
- Rust `hosts_mappings.rs` already applies the same mapping/default/managed-block rules and four-point penalties, but an open failure returns an empty report. Read failures and the 1 MiB cap set only the generic truncated bit; invalid UTF-8 is silently replaced.
- Rust `network_settings.rs` already bounds `scutil` commands to five seconds and 1 MiB output, rows to 24, each row to 256 characters, and notes to 8 KiB. Command/cap notes existed, but there were no `CheckStatus` entries and invalid UTF-8 was silently replaced. A nonzero `scutil` exit discarded any partial stdout even though the legacy shell pipelines could still display its rows; Rust now retains parseable partial rows and marks the checks INCOMPLETE.
- The standalone CLI renders `Report.check_statuses` in text and HTML, and its Bash-compatible JSON path rejects any recorded INCOMPLETE status. The Material UI has an explicit macOS-only status list that must be extended.
- Current workspace has an unrelated pre-existing modification in `runtimes/app-integration/src/features/release/release_package.rs`; leave it unstaged and untouched.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Emit independent statuses for Hosts, DNS, and proxy checks. | Their commands, bounds, and failure modes are independent and must not mask one another. |
| Treat valid DNS/proxy inventory rows as REVIEW without scoring them. | The shell explicitly presents configured network values for manual inspection. |
| Mark invalid UTF-8 INCOMPLETE while continuing lossy parsing for recoverable rows. | Retain observable data without claiming that all values were interpreted. |
| Retain parseable `scutil` stdout after nonzero exit and mark the corresponding status INCOMPLETE. | Match the legacy pipeline's visible partial output while reporting the command failure clearly. |
| Let INCOMPLETE take precedence over REVIEW and preserve existing rows/findings. | A partial scan can still provide evidence but must not appear complete. |

## Validation Limits
- No tests are requested; do not run tests.
- Host Cargo compilation does not validate a Windows/Linux target or actual `scutil`/Hosts UI behavior.
- The Machunt Bash source remains because this slice does not establish whole-script parity or retirement safety.

## Review Corrections
- Independent review found that nonzero `scutil` commands discarded partial stdout that the legacy pipeline could display. The collectors now preserve those rows, add the failure note, and mark coverage INCOMPLETE; the locked host compile passed again afterward.
