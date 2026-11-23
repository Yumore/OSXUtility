# Task Plan: Global Material UI Style

## Goal
Remove the duplicate in-content workspace banner and make common interactive controls align to a consistent Material height across the Rust egui app.

## Next Step
None. The screenshot requirements are implemented, verified, and ready for delivery.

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
- [x] Document test results
- **Status:** complete

### Phase 5: Delivery
- [x] Review outputs
- [x] Deliver to user
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Preserve existing Material palette, typography, and native window chrome. | The screenshot calls out a duplicate content header and inconsistent control heights; it does not request a new brand palette or removal of OS title-bar controls. |
| Normalize sizing in `app-material` and remove the shared banner in the app frame. | These are the common UI boundaries that affect every page without rewriting individual feature screens. |
| Keep navigation and route Preferences through the existing left navigation. | Removing the header's Preferences button must not remove access to settings. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| The first planning initializer invocation used a temporary working directory that did not yet exist. | Created the directory, reran the initializer, and moved the generated plan under `documents/planning/`. |
| An initial progress-log patch did not match the current file context. | Re-read the file and applied smaller, file-specific updates. |
| Full-file `rustfmt --check` on `app-unified/src/main.rs` showed formatting differences in unrelated root/module sections. | Left unrelated code unchanged; the edited theme file passed rustfmt, and the app passed `cargo check` plus `git diff --check`. |
| A diagnostic rustfmt check on a copied HEAD file could not resolve `#[path]` modules after moving the root file to `/tmp`. | Discarded the invalid diagnostic; retained the actual repository-path format result and compile verification. |
