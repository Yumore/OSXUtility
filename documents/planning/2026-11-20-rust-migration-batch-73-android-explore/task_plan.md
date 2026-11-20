# Task Plan: Rust Migration Batch 73 - Android Adaptation Explore

## Goal
Migrate the first-party, read-only Android settings exploration workflow from Python into the Rust adaptation CLI while preserving its device safety, TSV output, and platform packaging behavior.

## Next Step
Continue the project-wide Rust parity audit in the next migration batch; keep Android CleanAD sources until full parity and packaging are verified.

## Current Phase
Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm clean synchronized baseline and inspect local repository instructions.
- [x] Verify the Python explore workflow, Rust CLI capabilities, and packaging dependencies.
- [x] Record parity requirements and risk boundaries in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Add a separate integration adapter for the label-bearing, user-invoked TSV workflow; retain the current-page privacy-reduced JSON API.
- [x] Bind every device operation to the selected serial and revalidate package/component/title before navigation taps.
- [x] Define bounded package, page, row, field, and output limits; use create-new output semantics.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement settings navigation and switch-state collection in Rust without changing settings.
- [x] Wire the workflow into the adaptation CLI without removing Python snapshots.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run formatter and static checks; do not add/run tests unless requested.
- [x] Run a locked offline app-integration host compile.
- [x] Check app-cli target availability and record the missing Windows standard library.
- [x] Review that device exploration cannot click switch-like targets and that export remains bounded.
- **Status:** complete with platform limitation: app-cli's Windows-only dependencies cannot be host-compiled on macOS, and the Windows Rust target is not installed.

### Phase 5: Delivery
- [x] Update relevant project demand/logger documentation.
- [x] Review only this batch, commit one focused change, and push under existing user authorization.
- [x] Verify remote synchronization and preserve the Python workflow until parity/packaging is established.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Permit only validated navigation taps; never tap switches, agreements, permission prompts, or setting-changing controls. | The Python workflow navigates settings pages to record labels and states without changing device configuration; package/component/title checks and switch-ancestor checks fail closed. |
| Retain Python and its build scripts in this batch. | Rust implementation and target package parity must be verified before deleting the reference/standalone workflow. |
| Keep the overall language migration incomplete until legacy source and build entry points are accounted for. | Language counts include support and upstream assets and cannot prove feature parity. |
| Keep `AndroidExplorationReport` privacy-minimized and write labels only to the explicit adaptation TSV. | Existing current-page JSON is designed to omit UI text/package inventory; adaptation TSV is a separate human-reviewed local artifact. |
| Do not auto-accept agreements, grant permissions, or tap switch-like nodes. | Exploration is limited to navigation and observation; ambiguous or foreign-owner UI is skipped. |

## Errors Encountered
| Error | Attempt | Resolution |
|-------|---------|------------|
| Initializer invocation expanded `PWF_SKILL_DIR` before applying its inline environment assignment. | 1 | Called the initializer with its absolute script path; generated files were then copied to the required `documents/planning/` path. |
| First source-inventory and planning-log snippets had shell/Python quoting errors. | 1 | Re-ran extension counting with percent formatting and applied planning updates with a patch. |
| Focused cargo check found missing navigation helper visibility and a moved page snapshot; app-cli host check also reached Windows-only dependencies on macOS. | 1 | Made shared control checks crate-visible, cloned the page state at navigation, verified app-integration, and recorded that app-cli needs its unavailable Windows target. |
