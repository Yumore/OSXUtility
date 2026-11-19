# Task Plan: Rust Migration Batch 61 - Machunt TCP Socket Inventory

## Goal
Port Machunt section 8's current-user TCP listening-socket and established-connection inventory into the native macOS Rust audit and Material report with bounded execution/output, localized privacy disclosure, and no score changes.

## Next Step
Continue whole-project Rust migration with the next verified source-parity gap; complete each legacy component's parity and reachability review before removal.

## Current Phase
Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the full Rust migration by selecting a verified remaining Machunt Bash section
- [x] Confirm section 8 output is informational and omitted from app integration, while the Material report stores it transiently
- [x] Record query selectors, current-user/root behavior, privacy requirements, and validation limits in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a dedicated macOS socket inventory module using the existing bounded process runner
- [x] Define current-user behavior, root-only listener filtering, output limits, and localized status messages
- [x] Identify existing Material report and privacy disclosure surfaces
- **Status:** complete

### Phase 3: Implementation
- [x] Add listening and established TCP query/report notes to the native audit
- [x] Localize fixed labels, no-result/incomplete/cap states, and unprivileged visibility
- [x] Update existing cross-platform demand/logger records
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Check bounded arguments/output, root and non-root behavior, localization and transient report path
- [x] Run locked offline macOS host Cargo check and focused static checks; do not run tests or live socket queries
- [x] Record platform/runtime validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Create one issue-scoped commit containing this implementation and its records
- [x] Push the commit and verify origin synchronization
- [x] Deliver the slice while keeping the full-project goal active
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use direct `/usr/sbin/lsof` calls with the exact upstream selectors, 5-second timeouts, 1 MiB output caps, and fixed arguments. | Preserve the source inventory without a shell pipeline while bounding latency and output. |
| Keep the output as report notes with no finding or score penalty. | Upstream section 8 prints the connection tables as informational output and does not alter risk scores. |
| Do not request elevated privileges; report limited visibility for non-root runs and preserve the upstream root-only listener exclusions. | Retain the app's no-prompt behavior and explain which other-user sockets may be omitted. |
| Keep Machunt source and licenses until all standalone sections/features have native parity and a reachability audit passes. | Migrating one section does not authorize deleting the retained upstream scanner. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Whole-file rustfmt on `security_ui.rs` reordered unrelated imports and changed a pre-existing Defender status expression. | Restored both unrelated regions; only the new Machunt localization helper changes remain. The changed helper was inspected after formatting, while focused `rustfmt --check` targets the new module, audit module, and language dictionary. |
