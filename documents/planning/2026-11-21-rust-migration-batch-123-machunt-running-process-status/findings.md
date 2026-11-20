# Findings & Decisions

## Requirements
- Add explicit scan completion status for Machunt section 7 running-process checks.
- Preserve the current standalone-only execution, process filtering, signature categories, finding details, and risk-score penalties.
- Display structured status in CLI text/HTML and in Material UI with Simplified Chinese, Traditional Chinese, and English labels.
- Keep `OSXUtility/Resources/machunt.sh` and its MIT notice until all functionality and reachability gaps are resolved.

## Research Findings
- Batch 118's current coverage map lists `running_processes.rs` among collectors without `CheckStatus`; Batch 122 completed LaunchAgents/Daemons, leaving running processes as an independent next gap.
- Legacy section 7 runs `ps -axo pid=,user=,comm=`, skips non-absolute or non-filesystem executables and system paths under `/System`, `/usr/lib`, `/usr/libexec`, `/usr/sbin`, and `/usr/bin`. It flags unsigned, ad-hoc, or invalid signatures and executables under `/tmp`, `/private/tmp`, `/var/tmp`, `/Users/Shared`, or `.Trash`.
- Rust `running_processes::scan` uses an 8-second `/bin/ps` timeout and 4 MiB output cap, a 1,000 eligible-process cap, 3-second/128 KiB signature checks, and a 45-second total scan bound. It preserves findings at 12 points each and marks query/signature failures or safety caps as `Report.truncated`.
- The collector previously decoded stdout lossily, ignored command exit status, silently skipped unparseable lines, and did not add a structured `CheckStatus`; app integration can skip the standalone collector through its existing native-host ownership flag.
- The report model's `check_statuses` is macOS-only. The shared Material status loop must read it inside the existing macOS cfg boundary; common no-findings UI already treats any structured INCOMPLETE status as a warning.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve valid rows and findings when process output has a non-zero exit, non-UTF-8 bytes, or unparseable lines, but mark coverage INCOMPLETE. | Reporting usable evidence and coverage gaps together is safer than discarding partial process data. |
| Keep Developer ID processes informational as in the legacy section; only unsigned/ad-hoc/invalid signatures and suspicious paths create findings. | Section 7's shell code does not treat Developer ID as a running-process alert. |
| Let INCOMPLETE take precedence over REVIEW and preserve all observed findings and penalties. | Partial process visibility cannot be called complete even when a suspicious process was found. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`, section 7
- `runtimes/app-unified/src/features/security/machunt_audit/running_processes.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/planning/2026-11-21-rust-migration-batch-118-machunt-standalone-parity/findings.md`
