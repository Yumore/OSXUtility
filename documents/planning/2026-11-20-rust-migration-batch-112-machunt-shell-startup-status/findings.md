# Findings & Decisions

## Requirements

- Check the existing five HOME-relative files and `/etc/zshrc`, `/etc/profile`.
- Treat absent files as expected; treat missing/empty HOME, metadata errors, open/read failures, oversized files, and malformed UTF-8 as incomplete coverage.
- Retain a suspicious match and its existing 4-point per-file penalty even when that file or another path is incomplete.
- Preserve the regex, `path_helper` exclusion, maximum 1 MiB read, and privacy behavior.
- Add CLEAR/REVIEW/INCOMPLETE in the standalone CLI through its existing status renderer; do not alter shared Material/export schema.

## Research Findings

- `OSXUtility/Resources/machunt.sh` section 13 checks the five HOME-relative startup files plus two system-wide files, runs the existing suspicious-command regex, and filters `path_helper` lines.
- `shell_startup.rs` used `Path::is_file()`, which suppresses metadata errors; missing HOME returned an empty report without a note. It had a 1 MiB bound and marked open/read/size problems incomplete only after `is_file()` had succeeded.
- The existing CLI status renderer already supports section-level statuses in text and HTML.
- Batch 111 is pushed at `49f25dcd`. `HEAD`, `origin/main`, and remote `refs/heads/main` match; the unrelated release-package edit remains the only worktree modification.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Preserve system-wide checks if HOME is missing, but mark the combined check incomplete. | Retain available evidence without implying user-file coverage. |
| Treat invalid UTF-8 as incomplete while scanning lossy text. | Do not discard any recognizable suspicious line. |
| Let INCOMPLETE take precedence when any path cannot be fully checked, while preserving REVIEW scoring. | An observed match is evidence, but not proof that all required files were inspected. |

## Resources

- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/shell_startup.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
