# Task Plan: Rust Migration Batch 15 - Cleaner Toolbox Parity

## Goal
Audit four Cleaner Plus Toolbox feature lanes against the Python source and close confirmed gaps in their existing Rust Material implementations without deleting upstream/legacy sources.

## Next Step
Update the existing migration demand/logger, review and commit the three touched Rust files and plan, then push and verify remote state.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the active whole-project Rust migration goal and preserve the legacy deletion gate.
- [x] Confirm Batch 14 was pushed and the worktree is clean at `93cfe6de`.
- [x] Select four separate Toolbox features already represented by distinct Rust panels.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign one existing Python-to-Rust behavior pair to each worker and prohibit overlapping edits.
- [x] Keep shared translations, parent navigation wiring, docs, and delivery with root.
- [x] Do not add or run tests; root will run the permitted host Cargo check and diff/format review.
- **Status:** complete

### Phase 3: Implementation
- [x] Softlink operations/history parity: reviewed Python `_start_link_analysis`, `_start_link_task`, `_start_undo_link` against Rust; Rust already provides path selection/preview, recommendations, cancellation, explicit migration confirmation, progress, and identity-checked undo. Only history row order differs; both select the newest entry, so no feature gap requires a change.
- [x] Cache preset scanning/migration parity: Python starts a read-only cache preset scan on first Toolbox entry; Rust now lazily starts it once when the host is idle. Migration confirmation and execution flow remain unchanged.
- [x] Download organizer scan/delete parity: when the manual scan root is blank, Rust now falls back to all existing provider default roots as Python does; automatic entry scan remains limited to a single existing local root, and a non-empty manual root remains scoped. The three-language note explains the behavior.
- [x] Space usage scan/delete parity: compare Python `_start_space_scan`, `_start_space_delete`, `scan_space_usage_roots`, and `delete_toolbox_paths` with Rust `ccleaner_space_usage_panel.rs` and providers; confirmed the Rust flow preserves top-level size/threshold/result caps and adds safer revalidation, cancellation, explicit phrase confirmation, bounded selection, and recycle/permanent modes; no gap requiring a source change found.
- [x] Keep Python and upstream sources until full feature parity and reachability audits pass.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review all changed hunks and verify each feature’s actual Rust reachability.
- [x] Rerun `git diff --check`, targeted formatting review, and locked/offline macOS `app-unified` Cargo check after the localized error fix.
- [x] Do not run tests unless the user asks.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing demand/logger and this plan with exact implementation and validation status.
- [x] Commit each completed feature separately, docs separately; push under standing authorization.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep Python/upstream sources despite four Toolbox reviews. | The rest of the multi-page Cleaner Plus entry point and source reachability audit remain incomplete. |

## Review Notes
- No source issue remained after root fixed the download organizer's hardcoded Simplified Chinese empty-roots message to use the existing three-language key.
- Full-file `rustfmt --check` reports pre-existing style differences outside the changed cache/download panel hunks and around adjacent legacy language entries; `git diff --check` passes and touched code was reviewed without reformatting unrelated sections.
- Feature commits created: `dbf2701b` (cache preset first-entry scan) and `713a81cf` (manual scan of default Downloads/OneDrive roots plus three-language note); docs commit `81d7d97b` records the demand/logger and batch plan. The three commits were pushed to `origin/main`; local and remote both resolved to `81d7d97b7f612daaf07b690a13b0e3dee950532b`, with a clean worktree.

## Errors Encountered
| Error | Resolution |
|-------|------------|
