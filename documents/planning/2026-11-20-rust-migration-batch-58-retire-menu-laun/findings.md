# Findings & Decisions

## Requirements
- Continue the active project-wide migration to Rust and remove first-party non-Rust components only after parity and reachability review.
- Preserve the existing Rust GUI and current cross-platform Material application behavior.
- Do not remove build/maintenance or legacy CLI contracts as part of this narrow retirement.
- Update existing `documents/` records, keep all source edits issue-scoped, and push under the user's prior explicit authorization.

## Research Findings
- `scripts/StartDefenderMaintenanceMenu.ps1` is 13 lines. It derives the repository root and starts the root `AntiDefender.exe`; it contains no business logic or UI behavior.
- `README.md` documents the Rust Release GUI output as `AntiDefender.exe` and does not refer to this script. The exact path has no Rust app, release, or finalizer call site. Repository references are limited to `Sha256Sums.txt`, the `BuildRelease.Tests.ps1` static hygiene path list, a current Windows status sentence, and historical documents.
- The Rust build deploys `AntiDefender.exe` as `DeploymentFileKind::MainGui`; release staging is backed by a fixed asset allowlist and does not mention or force-include the PowerShell launcher. `BuildRelease.Tests.ps1` only scans the script for stale Dism++ tokens, so removing that path preserves its remaining checks.
- No tracked program references the launcher as a backend. This retirement removes the redundant script entry only; direct GUI startup and compatibility arguments are unchanged.
- Current tracked PowerShell-family source inventory is 229 files, most of which include upstream/support material. This batch retires one first-party wrapper and does not claim the full non-Rust cleanup gate is complete.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Delete the shim, remove its stale hash and static-test reference, and state that users launch the Rust GUI directly. | This removes an unreachable, behavior-free PowerShell wrapper while retaining the Rust feature itself. |
| Keep the migration history in the existing Windows comparison table and append to the existing Rust integration logger. | The repository requires current project evidence to remain in existing `documents/` records. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The initializer's slug was silently capped at 40 characters, making the first copy path invalid. | Copied from the exact path reported by the initializer into the matching `documents/planning/` directory. |

## Resources
-
