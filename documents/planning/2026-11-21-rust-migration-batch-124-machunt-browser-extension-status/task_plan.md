# Task Plan: Rust Migration Batch 124 Machunt Browser Extension Status

## Goal
Add explicit CLEAR, REVIEW, or INCOMPLETE status for Machunt section 10 browser extension inventory, and retain valid Chromium manifests that have no display name.

## Next Step
Continue the Rust migration by selecting the next Machunt coverage gap from the Batch 118 standalone CLI audit.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Select browser-extension inventory as a remaining standalone collector without `CheckStatus`
- [x] Compare legacy section 10 browser roots, nameless manifests, and output with the Rust scanner
- [x] Record expected missing roots, metadata failures, symlink handling, and all scan limits
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR/REVIEW/INCOMPLETE precedence for informational extension inventory
- [x] Preserve current discovery, privacy, and standalone-only behavior while retaining nameless manifests
- [x] Add localized Material status and incomplete-note mappings in three languages
- **Status:** complete

### Phase 3: Implementation
- [x] Add status emission to the browser extension scanner
- [x] Treat missing HOME and partial directory/manifest coverage as INCOMPLETE
- [x] Add a Material status row without changing export schemas
- [x] Keep valid nameless Chromium manifests in the extension inventory
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and diff checks
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Independently review root handling, limits, outcome precedence, and cfg boundaries
- [x] Record live browser inventory, GUI, and non-macOS validations not run
- **Status:** complete

### Phase 5: Delivery
- [x] Update the migration demand document and planning log
- [x] Review only task files and preserve unrelated worktree changes
- [x] Commit the batch, push under existing authorization, and verify remote synchronization
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Missing browser/profile roots are normal absences; missing, empty, or non-directory HOME is incomplete coverage. | Browsers may not be installed, while no usable HOME means the intended per-user roots could not be resolved. |
| Treat any discovered extension as REVIEW for manual inspection, and emit CLEAR only after complete scans find none. | The legacy section inventories extensions as review information but does not classify them as malicious. |
| Let INCOMPLETE take precedence over REVIEW and preserve discovered extension notes. | Partial inventory must not conceal entries that were read successfully. |
| Use a Chromium extension directory ID as the display name when a valid manifest has no `name`. | The shell still prints that manifest's directory and an empty name; the Rust inventory should not silently drop it. |
| Do not report an empty Safari inventory if any candidate could not be inspected. | Avoid a clean-sounding note when a symlink or metadata error made that inventory incomplete. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
