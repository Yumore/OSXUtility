# Findings & Decisions

## Requirements
- Match Machunt section 11's SUID/SGID detection roots and preserve existing score/finding behavior.
- Emit CLEAR only when all configured scan roots were covered without read or safety-limit gaps; emit REVIEW when entries were found; emit INCOMPLETE for any root, traversal, or bound gap.
- Preserve concrete findings even when the section is incomplete.
- Avoid scanning the same canonical directory twice and reject unexpected root redirection.
- Keep changes scoped to the Rust collector and migration documents; preserve unrelated edits.

## Research Findings
- Upstream section 11 in `OSXUtility/Resources/machunt.sh` runs `find /Applications /Users /tmp /private/tmp /var/tmp /Library -xdev` for regular files with SUID or SGID bits, excludes paths containing `/System/`, and reports a high-severity alert per match.
- Rust `suid_files.rs` uses the same six roots, device-bound traversal, 100,000-entry and 30-second limits, and 12-point penalty per matching file. It stores matches as `other_findings` rather than exposing raw paths, consistent with the existing integrated behavior.
- Rust already marks nested `read_dir`, entry, and metadata errors plus safety limits incomplete, but silently skips failed root `symlink_metadata` calls and roots that are not directories. It does not emit a `CheckStatus` for the section.
- A limit can be reached in the final root's last directory loop, after which the outer loop has no next iteration to set the existing `incomplete` flag. The result was marked truncated but could still be labeled CLEAR/REVIEW; the final limit check must also set the section outcome to INCOMPLETE.
- On the current macOS host, `/tmp` is a symlink to `/private/tmp`; both paths are explicit roots. `/var/tmp` resolves to `/private/var/tmp`. Treating all symlink roots as failed would make every scan appear incomplete despite the equivalent private root being scanned.
- Canonical-root resolution can cover `/tmp` once as `/private/tmp`; duplicate canonical roots should be skipped. Only `/tmp -> /private/tmp` and `/var/tmp -> /private/var/tmp` are accepted aliases; other redirections should be incomplete and skipped.
- Batch 108 pushed at `7bc1835d`; current `HEAD` and `origin/main` match. The unrelated `release_package.rs` modification remains present and unstaged. No Cargo build is active.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Canonicalize fixed roots and deduplicate successful canonical paths. | Prevent duplicate SUID score penalties for `/tmp` and `/private/tmp`. |
| Restrict canonical targets for the two known macOS aliases. | Keep coverage stable without following an unexpectedly redirected root. |
| Include every unresolved configured root in the section's incomplete state. | Explicitly report coverage gaps instead of interpreting skipped roots as clean. |
| Add one section status to the existing standalone CLI report, leaving other report schemas untouched. | This is the retained Machunt section status gap identified in the migration ledger. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The scanner already lists `/tmp` and `/private/tmp`, while the former is a symlink to the latter on this host. | Resolve and deduplicate expected aliases so coverage remains complete without scanning twice. |

## Resources
- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/suid_files.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
