# Task Plan: Clean Up Retired Non-Rust Sources

## Goal
Remove only first-party non-Rust implementation files proven to be retired after Rust migration, while preserving runtime assets, build tools, platform resources, documentation, and vendored upstream sources still needed by the project.

## Next Step
Independently review the staged scope and remaining historical references, then commit and verify the requested remote update.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Interpret cleanup as retired first-party implementation sources, not every non-Rust file.
- [x] Confirm repository state and existing migration documentation.
- [x] Inventory candidates and verify whether each is still used.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Classify candidates as retired, required, third-party, or uncertain.
- [x] Record the cleanup scope and expected verification.
- **Status:** complete

### Phase 3: Implementation
- [x] Delete `PowerShellRuntime.psm1`, `ReleasePackage.psm1`, and `ReportWriter.psm1` plus their `Sha256Sums.txt` entries.
- [x] Update the existing cleanup and Rust migration records.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Check remaining references and repository diff.
- [x] Run focused non-test static validation if available.
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review removals for build/runtime dependencies and unrelated changes.
- [ ] Commit only the cleanup changes and verify push state.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep non-Rust runtime data, binary dependencies, platform resources, build orchestration, and vendored projects unless proven unused. | The existing migration record identifies assets and platform-specific helpers required by build/runtime, while file extension alone does not establish that a resource is obsolete. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial planning initializer command expanded `PWF_SKILL_DIR` before assigning it. | Assigned and exported the variable in a preceding shell statement, then initialized the plan in `documents/planning/` as required by repository instructions. |

## Supplemental Errors
| Error | Resolution |
|-------|------------|
| Documentation append patches did not match guessed historical text and an empty hunk was rejected. | Re-read the exact file tails and use an append-only update; no source files were affected. |
