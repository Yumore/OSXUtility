# Task Plan: Rust Migration Batch 69 - Machunt Report Export

## Goal
Bring Machunt's standalone text, JSON, and self-contained HTML report export into the native Rust Material panel, with explicit user-selected destinations and three-language UI.

## Full Objective
Continue migrating the project to Rust and the unified egui + Material app. This batch covers report export only; it does not establish full Machunt parity or whole-project migration completion.

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify the branch, remote, and current Rust migration state.
- [x] Trace Machunt's existing report outputs and the Rust report model/UI.
- [x] Revalidate the proposed Windows MRU candidate against current Rust source.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Select report export as a reachable feature gap: standalone Machunt always writes text and can additionally produce JSON and HTML; the Rust panel currently only renders the report.
- [x] Keep reports local and user-directed; do not auto-copy to Desktop or write to automation history.
- [x] Implement bounded text, JSON, and HTML renderers plus native save dialogs.
- [x] Localize panel controls and safe status messages in Simplified Chinese, Traditional Chinese, and English.
- **Status:** complete

### Phase 3: Implementation
- [x] Add focused export module and connect it to the Material report card.
- [x] Update the existing cross-platform migration demand and logger.
- **Status:** complete

### Phase 4: Verification & Review
- [x] Run focused Rust formatting, localization key checks, and `git diff --check`.
- [x] Run locked offline macOS host `cargo check`; do not run tests.
- [x] Independently review HTML escaping, output bounds, privacy disclosure, and unrelated changes.
- **Status:** complete

### Phase 5: Delivery
- [x] Create one scoped local commit after review (`e12e50b0`).
- [x] Push under the user's existing explicit authorization and verify `HEAD == origin/main`.
- [x] Report validation limits and remaining project migration gaps.
- **Status:** complete

## Decisions
- Keep the legacy Machunt script and MIT notice as upstream reference; standalone reachability and full parity are still under review.
- Export only the current in-memory report to a path explicitly selected by the user. Do not add automatic Desktop copies or persist report contents in task history.
- Treat Windows MRU as already migrated in the current Rust tree; do not duplicate its implementation.

## Errors
- The initial Batch 69 plan targeted Cleaner Plus diagnostics, but that path already has Rust Activity/session diagnostics. It was repurposed before implementation.
- The Windows MRU audit lead was also already covered by `WindowsKuduPrivacyTraces`, including snapshot revalidation, ordering-value handling, partial group results, and recoverable backups.
- The first host compile caught a missing `crate::machunt_audit` import in the UI helper; added the import and the follow-up locked host check passed.
