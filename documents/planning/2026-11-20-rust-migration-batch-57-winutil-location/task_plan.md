# Task Plan: Rust Migration Batch 57 - WinUtil Location Privacy

## Goal
Implement the pinned WinUtil `WPFTweaksLocation` behavior in the Rust unified Windows privacy UI with reversible state and explicit source attribution.

## Next Step
Complete the independent review, issue-scoped local commit, and authorized push; verify the remote and final worktree state.

## Current Phase
Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify the exact pinned upstream values and applicability.
- [x] Trace the current Rust settings, registry actions, recovery journal, and Material UI.
- [x] Record current migration state and the selected gap in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define reversible value and recovery semantics for every Location setting.
- [x] Choose localization labels and map settings into the existing Material UI.
- [x] Validate the planning file at its explicit `documents/planning/` path.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the catalog, Windows provider actions, recovery support, UI labels, and source records.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, static checks, and the permitted macOS host compile check.
- [x] Record that this host check does not compile Windows-only registry code or validate Windows runtime behavior.
- [x] Independently review the complete issue-scoped code/doc diff for regressions.
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review the complete issue-scoped diff.
- [x] Commit the issue-scoped changes locally.
- [ ] Push under the user's standing authorization and verify remote/worktree state.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Treat each upstream Location value as its own reversible setting. | A single aggregate toggle could misrepresent partial or externally changed system state. |
| Preserve pre-change values and types in the existing recovery journal. | Rollback must restore each machine's prior state rather than assume upstream defaults. |
| Keep source provenance distinct from Kudu privacy definitions. | WinUtil and Kudu are separate upstream feature sets. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial plan replacement removed the generated skeleton instead of preserving it. | Recreated the file immediately with the native phase/status markers and will validate the explicit path before implementation. |
| Combined findings/progress patch did not match the generated template context. | Inspect the two generated files and apply smaller patches against their exact headings. |
| Two initial `rg` queries targeted a nonexistent `runtimes/app-unified/src/language` directory. | Locate the actual locale source with `rg --files` and restrict searches to existing paths. |
| Follow-up combined findings/plan patch did not match its current context. | Re-read the current findings and plan sections; apply each file update separately. |
| A second combined findings update missed a template-table context. | Re-read the exact decision and issue-table headings; patch only the decisions first. |
| Plan phase status patch missed a changed context after phase markers had already been updated. | Re-read numbered plan lines and changed `Current Phase` separately. |
| Initial focused `rustfmt --check` found unformatted new lines plus historical formatting in the unified recovery panel. | Run rustfmt on files without historical differences and format only the changed target-label block in that panel. |
