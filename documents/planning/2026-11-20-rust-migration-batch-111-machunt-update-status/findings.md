# Findings & Decisions

## Requirements

- Inspect both `/Library/Preferences/com.apple.SoftwareUpdate` keys: `ConfigDataInstall` and `CriticalUpdateInstall`.
- Report CLEAR only when both queries exit successfully and return recognized enabled values.
- Preserve the existing 12-point penalty and one hidden finding when either recognized value is `0`.
- Report REVIEW for a fully queried disabled setting; report INCOMPLETE if any required query fails or returns an unrecognized value, retaining any disabled-setting evidence.
- Keep shared Material/export schema and existing report privacy behavior unchanged.

## Research Findings

- `OSXUtility/Resources/machunt.sh` section 16 reads both settings and signals disabled updates when either exact value is `0`; otherwise it says updates appear enabled.
- `security_updates.rs` already runs both bounded `defaults read` commands and applies the existing 12-point penalty once, but it ignored nonzero exit status and treated every nonzero or unknown output as enabled. It did not add a structured check status.
- The standalone Rust CLI already renders `CheckStatus` in both text and HTML, so no separate rendering changes are needed.
- Batch 110 is at `c6ddaef2` on `HEAD` and `origin/main`. The only pre-existing worktree edit is `runtimes/app-integration/src/features/release/release_package.rs`; it must remain untouched.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Recognize exact trimmed `0` as disabled and `1` as enabled. | Unknown output must not be called clear; these are the source script's canonical boolean representations. |
| Parse stdout even when exit status is unsuccessful. | Preserve an observed disabled setting while marking the overall two-key coverage incomplete. |
| Give INCOMPLETE precedence over REVIEW when any required query is uncertain. | A finding remains visible in score accounting, while the summary states that coverage is incomplete. |
| Add the status to standalone CLI report only. | Preserve Material/shared export schema and app integration behavior. |

## Resources

- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/security_updates.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
