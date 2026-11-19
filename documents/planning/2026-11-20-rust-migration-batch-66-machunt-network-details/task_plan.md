# Task Plan: Rust Migration Batch 66 - Machunt Network Neighborhood Details

## Goal
Complete Machunt section 20's informational default-gateway, Wi-Fi SSID, and ARP-neighbor output in the native Rust Material audit while preserving duplicate-MAC scoring and bounded read-only behavior.

## Current Phase
Complete

## Delivery
- Feature commit `d03908d2` was pushed to `origin/main`.
- Verified `HEAD == origin/main == d03908d2`; the worktree is clean.
- Continue the project-wide Rust migration with the next audited parity gap.

## Phases

### Phase 1: Requirements and Discovery
- [x] Compare Machunt section 20 with the current Rust collector.
- [x] Confirm the Rust collector already scores repeated MAC addresses but omits gateway, SSID, ARP rows, and duplicate address detail.
- [x] Confirm report notes remain transient and are localized at the Material boundary.

### Phase 2: Planning and Structure
- [x] Reuse the existing bounded subprocess helper and `Report.notes` contract.
- [x] Keep the new information read-only, informational, and capped; preserve the existing duplicate-MAC score penalty.
- [x] Extend the three-language privacy disclosure because gateway, network name, and ARP data can identify the user's local network.

### Phase 3: Implementation
- [x] Add bounded `route -n get default` and `ipconfig getsummary en0` queries.
- [x] Show bounded ARP neighbor rows and duplicate-MAC details from the existing single ARP query.
- [x] Add localized states for empty, failed, and capped output.

### Phase 4: Verification and Review
- [x] Run focused formatting and diff checks.
- [x] Audit the new localization keys and placeholders.
- [x] Run locked offline macOS host Cargo check.
- [x] Independently review command bounds, parsing, privacy, score invariants, and failure paths.
- [x] Record platform/runtime validation limits.

### Phase 5: Delivery
- [x] Create one issue-scoped commit after review.
- [x] Push the authorized migration change and verify remote synchronization.

## Decisions
| Decision | Reason |
|---|---|
| Reuse `run_bounded_output` and fixed argument lists. | Avoid shell evaluation and keep each native query time/output bounded. |
| Keep gateway, Wi-Fi, and ARP data in report notes only. | Machunt section 20 treats these rows as informational; only duplicate MACs affect the score. |
| Display at most 40 rows and 384 characters per ARP row. | Prevent local network inventory from overwhelming the report. |
| Include a privacy disclosure for gateway, SSID, and ARP data. | These values can expose the user's local network identity and devices. |

## Validation Limits
- Do not add or run tests unless the user explicitly requests them.
- Host compilation does not prove real macOS command output, UI rendering, or Windows/Linux behavior.
