# Task Plan: Rust Migration Batch 55 - Pi Session Import

## Goal
Assess and, if the app-agent lifecycle supports it safely, migrate Pi `/import` session-file behavior into the Material chat UI while preserving canonical JSONL history, recovery metadata, and active-session invariants.

## Next Step
Stage only the reviewed Batch 55 implementation and documentation, commit and push it, then verify the remote tip and clean worktree.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define approach
- [x] Create project structure
- **Status:** complete

### Phase 3: Implementation
- [x] Execute the plan
- [x] Write to files before executing
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Verify requirements met
- [x] Document validation results
- **Status:** complete

### Phase 5: Delivery
- [x] Review outputs
- [x] Commit and push the verified slice under the user's prior instruction
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Preserve canonical JSONL import semantics and session activation invariants. | A file copy alone would not provide Pi session import parity and may corrupt recovery or runtime bindings. |
| Use the Material UI's existing session restart path after the worker reports the imported ID. | The session is rebuilt with its normal startup trust, provider, resource, and extension setup. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial source-count command had Python quoting syntax error. | Replaced it with a simpler counting expression; no repository files were affected. |
| Temporary planning directory could not be removed while its generated `.active_plan` remained. | Removed only that generated pointer, then removed the temporary `.planning` directory; task files now live under `documents/planning/` as required by AGENTS.md. |
| First documentation patch did not match the generated table separator. | Re-read the initialized files and applied updates against their exact structure. |
| Combined implementation/documentation patch targeted a demand heading that is not present in the existing file. | Appended the demand entry at the file's actual end. |
| Initial locked Cargo check refused the new direct `tempfile` dependency because `Cargo.lock` had not yet recorded the app-agent dependency edge. | Regenerated the lockfile offline, then passed the locked host check. |
