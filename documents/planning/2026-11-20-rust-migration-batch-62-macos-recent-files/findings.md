# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration; Batch 62 closes one verified Machunt standalone-only behavior without declaring the whole migration complete.
- Port section 12's informational scan of `/Library/LaunchAgents`, `/Library/LaunchDaemons`, `$HOME/Library/LaunchAgents`, `/etc`, `/Library/PrivilegedHelperTools`, and `$HOME/Library/Preferences`; match the seven-day modified-time window and max depth 2.
- Exclude paths ending in `.plist.lockfile` and paths containing `/com.apple.`. Do not read file content or change score/findings.
- Keep filesystem traversal read-only, avoid following child symlinks, bound elapsed time, entries and displayed output, and report incomplete/capped scans clearly.
- Localize fixed user-facing messages in Simplified Chinese, Traditional Chinese, and English. Paths remain in the transient report only.
- Do not delete or edit third-party Machunt source in this partial batch. Do not add or run tests unless explicitly requested.

## Research Findings
- Branch `main` is clean and synchronized after Batch 61 at `f0ecc55b`.
- Machunt v2.0.0 MIT section 12 runs `find` on six roots, with `-maxdepth 2 -type f -mtime -7`, suppresses stderr, filters `\.plist\.lockfile$|/com\.apple\.`, and prints remaining paths. It creates no finding or score penalty and does not inspect file contents.
- No recent-configuration-file scanner exists in `machunt_audit`; existing native modules already include quarantined-download and browser-extension scans, but they have different roots, filters and semantics.
- The Material UI renders `Report.notes` transiently; the automation history stores only a score/count summary. The current Machunt privacy disclosure already mentions paths.
- Batch 61 moved section 8 and Batch 60 section 9 into dedicated Rust modules. Other standalone Machunt sections and the upstream script remain, so this increment is not a full source cleanup.
- The scanner resolves configured root aliases such as `/etc`, but uses `symlink_metadata` for child entries and does not descend into child symlink directories. Root and directory device/inode identity is checked around enumeration.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a dedicated `recent_configuration_files.rs` scanner registered only on macOS. | Keep section 12 independent from quarantine downloads, persistence signatures and Hosts scanning. |
| Traverse root directories to depth 2 without following child symlinks, with a five-second scan budget and 5,000-entry inspection cap. | Prevent a security audit from turning into an unbounded directory walk. |
| Preserve the source root order, resolve root aliases such as `/etc`, exclude Apple path subtrees, and apply the `.plist.lockfile` suffix filter to files after type inspection. | Keep partial scans predictable and match the source's post-`-type f` grep filters without pruning similarly named directories. |
| Retain at most 100 sorted paths at 512 characters each and report output/scan caps as incomplete. | Bound the Material report while retaining actionable locations. |
| Show paths only in report notes; add no score penalty or finding. | Preserve the source section's informational behavior and existing persistence boundary. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
