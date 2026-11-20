# Task Plan: Batch 107 Machunt known-IOC status

## Goal
Report truthful CLEAR/REVIEW/INCOMPLETE outcomes for Machunt's known malware-indicator path and Apple-masquerading launch-item scan without hiding permission or traversal failures.

## Next Step
Batch 107 is delivered; continue with the next verified Rust parity gap.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare Bash section 14 with Rust known-IOC collection
- [x] Trace filesystem, PlistBuddy, signature, and scan-bound failure paths
- [x] Record truthful completion criteria and safety constraints
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Reuse `CheckStatus` and existing CLI text/HTML rendering
- [x] Only mark CLEAR after all direct paths and recursive checks complete
- [x] Keep paths, findings, scoring, and report schema unchanged
- **Status:** complete

### Phase 3: Implementation
- [x] Track direct-path query failures and inaccessible/missing tree roots separately
- [x] Require candidate plist program resolution and signature checks to complete
- [x] Propagate unavailable codesign as an incomplete query instead of an invalid-signature finding
- [x] Emit exactly one truthful section outcome and update the demand record
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped formatting and diff checks
- [x] Run locked offline macOS host Cargo check after checking for active builds
- [x] Independently review clean, hit, permission, malformed plist, and bounds paths
- [x] Record tests and unavailable runtime/platform validation
- **Status:** complete

### Phase 5: Delivery
- [x] Commit only reviewed Batch 107 files
- [x] Push to the previously requested origin and verify remote sync
- [x] Preserve the unrelated release-package worktree edit
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Only successful `try_exists` results count as completed direct path checks. | `Path::exists` suppresses metadata errors, which could otherwise produce a false clean result. |
| Missing launch-item roots are acceptable; permission, traversal, parse, timeout, or signature-query errors make the section incomplete. | An unavailable check cannot substantiate a clean outcome. |
| Incompleteness takes precedence in section status while all concrete findings remain visible. | A partial scan must not claim full coverage; findings are still presented individually. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| The initial planning patch used a mismatched table-row context and was rejected without applying. | Re-read the exact plan and findings text, then applied smaller exact-context updates. |
