# Findings & Decisions

## Requirements
- Preserve the Rust CLI's report parity for Machunt section 5 (configuration profiles) and section 6 (kernel/system extensions).
- A section may be CLEAR only when its required command completed successfully and its output could be interpreted; unavailable/failed/timed-out/output-capped queries must be INCOMPLETE.
- Keep concrete findings and existing score penalties visible even if another query in the same section is incomplete.
- Do not modify the shared Material export schema or unrelated user changes.

## Research Findings
- Pinned in-repository Machunt source is `OSXUtility/Resources/machunt.sh`; sections 5 and 6 are around lines 414–455.
- Section 5 runs both `profiles list -all` and `profiles show`, searches for `attribute`, `profileIdentifier`, or `_computerlevel`, and otherwise prints a clean message. It swallows stderr and currently cannot distinguish command failure from no profile markers.
- Rust `configuration_profiles.rs` runs the corresponding commands with bounded 8-second/2-MiB output, but it treats an unavailable executable as no finding, accepts nonzero command output as if successful, and emits no positive status. It records a finding and 12-point penalty when a profile marker is detected.
- Section 6 reports non-Apple kernel extensions and enabled/activated third-party system extensions, with “none (or restricted)” / “none listed” messages when no candidates are printed.
- Rust `kernel_extensions.rs` uses bounded commands and preserves candidate findings, but it ignores nonzero exit status and treats unavailable commands as empty output; it emits no positive status. Kext query parsing assumes the first output line is a header but does not validate it.
- `CheckStatus` with CLEAR/Finding/Incomplete is rendered by standalone Rust text and HTML CLI reports. Batch 106/107 established that incomplete coverage must not erase concrete findings.
- Current `main` and `origin/main` match at `2777543935fb032cd25f31008bd24e54a265cb79`. The pre-existing `release_package.rs` worktree modification is unrelated and must remain unstaged.
- An unrelated Gradle build is running in the separate SpiderMan repository; no Cargo build was running at discovery time.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve findings from nonzero command output, but classify the section as INCOMPLETE. | Partial output can contain actionable evidence even when the command failed. |
| Require recognizable successful kext output before reporting a clear kernel-extension result. | A missing command or malformed/empty output cannot establish absence. |
| Treat successful systemextensionsctl output with no matching third-party active entries as CLEAR. | This matches the upstream “none listed” outcome while still requiring the command to finish successfully. |
| Keep the existing Material/shared export schema unchanged. | This batch closes the standalone report status gap without changing downstream consumers. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The planning skill's initializer writes below `.planning`, while project instructions require `documents/planning/`. | Initialized in `/tmp`, then copied generated files to the required task directory. |

## Resources
- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/configuration_profiles.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/kernel_extensions.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
