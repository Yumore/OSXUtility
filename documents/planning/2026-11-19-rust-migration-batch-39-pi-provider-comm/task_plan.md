# Task Plan: Rust Migration Batch 39 - Pi Material Provider Command

## Goal
Map the pinned pi-rust `/provider` command to the existing egui + Material model and provider-settings flows, with three-language labels and no implicit provider removal.

## Next Step
Continue the broader Rust migration in the next batch; this delivery does not complete the project migration.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm Batch 15 localization repair is already present and pushed; avoid duplicating it.
- [x] Verify Machunt deep log, Kudu process-tree operations, and Pi command autocomplete are already represented in Rust.
- [x] Compare pinned pi-rust `/provider` behavior with the current Material chat and provider-settings views.
- [x] Record exact command behaviors and the remaining integration gap in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Route `/provider` without arguments to the existing model selector for a live provider/model switch.
- [x] Route `/provider <provider-id>` to the best matching currently available model and persist the accepted provider/model default only after the runtime confirms the switch.
- [x] Route `/provider add|new` and `/provider remove <id>` to the existing provider settings page; retain its visible user review and confirmation flow.
- [x] Keep unknown/unavailable provider IDs as localized no-change outcomes; do not send reserved built-in commands to the model.
- **Status:** complete

### Phase 3: Implementation
- [x] Add the provider command parser/dispatch and successful-switch persistence.
- [x] Connect settings navigation from the chat panel to Agent Settings.
- [x] Add provider help/autocomplete descriptions and Simplified Chinese, Traditional Chinese, and English outcomes.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Do not add or run tests unless explicitly requested.
- [x] Run focused Rust formatting, localization checks, `git diff --check`, and locked offline macOS host `cargo check`.
- [x] Independently review provider identity matching, busy state, persistence timing, settings navigation, and unknown-command behavior.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing Pi demand and integration logger with the delivered mapping and verification limits.
- [x] Commit only this batch, push under standing authorization, and verify remote and worktree state.
- [x] Keep the overall Rust migration active; do not remove legacy/upstream code or claim completion.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use only the provider IDs already present in the active session model catalog for direct switching. | Avoid inventing provider aliases or switching to a provider that has no authenticated model in the session. |
| Resolve a provider switch by current model, then saved default model, then the first active-session model for that provider. | This follows pi-rust's selection preference without exposing credentials or reimplementing its provider catalog. |
| Send add/remove requests to the existing Settings page instead of mutating configuration from the slash command. | Material settings provide a reviewable flow; provider removal retains the UI confirmation step. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial initializer command expanded its same-command variable before assignment and tried `/scripts/init-session.sh`. | Re-ran using the absolute skill script path, then moved the initialized plan from the skill's default `.planning/` location into the required `documents/planning/` location and removed the temporary directory. |
| The first localization audit pattern stopped at `],` inside the English sentence and falsely reported malformed entries. | Replaced it with a line-anchored Rust string-literal extraction; all six new keys have exactly three translations. |
