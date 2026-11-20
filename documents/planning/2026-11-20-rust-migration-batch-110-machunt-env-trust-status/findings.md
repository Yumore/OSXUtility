# Findings & Decisions

## Requirements
- Preserve the app-integration behavior for Machunt section 22: inspect only `$HOME/.MacOSX/environment.plist` and do not add the standalone-script DYLD launch-item traversal.
- For section 22, report CLEAR only when HOME is available and the legacy file is absent/non-file; report REVIEW when it is present; report INCOMPLETE when HOME or metadata cannot be determined.
- For section 23, report CLEAR only when all required trust-settings commands complete successfully without certificate records; preserve a detected record even if another scope fails, with overall INCOMPLETE status.
- Keep existing finding scoring and the shared Material export schema; changes are confined to standalone CLI status output and the two collectors.

## Research Findings
- `OSXUtility/Resources/machunt.sh` section 22 checks `-f "$HOME/.MacOSX/environment.plist"`, records a high finding when present, and otherwise reports absence. The additional DYLD launch-item loop belongs to the independent script path; project documentation confirms app integration skipped section 2, so `LAUNCH_DIRS` was unavailable to section 22 there.
- Rust `environment_persistence.rs` currently substitutes `/` when HOME is absent and uses `metadata(...).is_ok_and(...)`, silently treating missing HOME and metadata errors like an absent file. It preserves the 12-point penalty and one other-finding count when the file exists.
- Section 23 runs current-user trust settings and, when root, administrator trust settings. The upstream script counts matching `Cert [0-9]+:` lines and otherwise reports none.
- Rust `trusted_certificates.rs` detects matching records and marks spawn/timeout/output errors incomplete, but ignores `BoundedCommandOutput.success`; failed commands that yield no records can incorrectly look clear. It stores a single 12-point/one-finding result without exposing certificate details.
- Batch 109 pushed at `9ca4885c`; current `HEAD` and `origin/main` match. The only worktree modification is the unrelated `release_package.rs` edit. No Cargo build is active.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use `std::env::var_os("HOME")` without substituting the filesystem root; preserve the existing path otherwise. | Do not inspect or imply the state of `/.MacOSX/environment.plist` as the user's home. |
| Treat `NotFound` for the environment file as absence, and other metadata errors as incomplete. | Missing file is the expected clean state; permission or path errors hide the answer. |
| Check command exit status for each trust-settings scope, but still parse stdout on failure. | Partial output may contain a certificate finding even when coverage is incomplete. |
| Preserve score/findings and do not add certificate identity or plist contents to reports. | Keep the existing app security/privacy behavior intact. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The standalone script's section 22 contains a DYLD scan that the app-integrated Rust collector intentionally does not implement. | Keep this batch scoped to the app's existing environment.plist behavior; no new DYLD checks. |

## Resources
- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/environment_persistence.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/trusted_certificates.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
