# Findings & Decisions

## Requirements

- Query local account names, then read each account's `IsHidden`, `UserShell`, and `UniqueID` values using the existing 2-second command and 256 KiB stream limits.
- Preserve critical/-30 per hidden UID>=500 account with an interactive shell.
- When not root, preserve the one medium/-4 sudoers visibility warning.
- When root, inspect visible non-README regular files under `/etc/sudoers.d` for `NOPASSWD|ALL *= *\(ALL`; preserve critical/-30 per matching file.
- Keep the 1,000-user, 1,000-sudoers-file, 1 MiB-per-file, and 45-second bounds.
- Do not add account names, group membership, sudoers paths, or file contents to mapped findings.

## Research Findings

- `accounts.rs` previously did not check `dscl` command success or UTF-8 validity, and it treated unavailable command results as clean empty output.
- Missing `IsHidden` is expected for ordinary accounts; other missing attributes or failed queries prevent a reliable hidden-login classification.
- Sudoers directory-read and iterator errors were silently skipped. `Path::is_file()` also suppressed metadata failures, and file reads did not flag malformed UTF-8.
- The standalone Rust CLI already renders structured check statuses; `export::json` does not serialize the internal status vector.
- Upstream section 18 prints admin-group and ordinary account listings only to text. Existing Rust intentionally maps hidden-account and sudoers warnings to `other_findings` without exposing names or rules.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| A nonzero `IsHidden` query containing `No such key` and no attribute value is an expected absent flag. | This preserves clean handling of optional hidden markers without hiding other DSCL errors. |
| Any other failed attribute query or unrecognized required UID/shell value is incomplete. | Unknown account state must not be reported as clear. |
| Findings discovered from partial command/file output keep their original score penalties. | Evidence remains actionable even when other checks fail. |
| Use nonblocking opens for sudoers files and retain the existing regular-file check. | Avoid a path swap to a FIFO hanging this read-only audit. |

## Validation Limits

- No tests or live DSCL/sudoers scans are planned unless requested.
- The locked offline Cargo check covers the local macOS host only; it does not validate GUI behavior or Windows/Linux targets/runs.
