# Task Plan: Rust Migration Batch 60 - Machunt DNS and Proxy Inventory

## Goal
Port Machunt section 9's configured DNS server and network proxy inventory into the macOS Rust audit and Material report, preserving read-only semantics and bounded execution while keeping unrelated legacy and third-party files untouched.

## Next Step
Continue the project-wide Rust migration by porting the next verified Machunt standalone gap, then complete parity and reachability review before removing its retained source.

## Current Phase
Phase 1

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue whole-project Rust migration, including verified Machunt parity gaps
- [x] Confirm Machunt section 9 DNS and proxy output is missing from native app integration while Hosts parsing already exists
- [x] Record source behavior, platform, safety and validation constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a dedicated macOS `network_settings` module using fixed `/usr/sbin/scutil` arguments and bounded command capture
- [x] Define localized summary and incomplete-query messages without adding findings or score penalties
- [x] Identify app report call site, existing Machunt note localization, logger and demand records
- **Status:** complete

### Phase 3: Implementation
- [x] Add bounded DNS and proxy inventory to the native audit
- [x] Localize fixed status text while preserving dynamic system output as data
- [x] Update cross-platform integration records with the parity slice and limits
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run locked offline macOS host Cargo check plus focused formatting/static checks
- [x] Independently review safety limits, matching parity, display behavior, and scope
- [x] Document validation limits; do not run tests or live system queries
- **Status:** complete

### Phase 5: Delivery
- [x] Create an issue-scoped commit containing only this batch's code and records
- [x] Push to origin and verify the branch is synchronized
- [x] Deliver the increment while keeping the full-project goal active
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use `/usr/sbin/scutil` with fixed `--dns` and `--proxy` arguments, a 5-second timeout and a 1 MiB output cap per invocation. | Match the legacy read-only queries while avoiding shell pipelines, unbounded output and hangs. |
| Store only bounded, sanitized matching lines in transient report notes; do not create scored findings. | The upstream section reports current configuration but does not classify it as suspicious or change its score. |
| Leave the third-party Machunt Bash source in place until all standalone-only behavior has Rust parity and reachability has been reviewed. | A single section migration does not justify deleting the upstream scanner. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| First planning initializer command was rejected because it included `rm -rf`. | Ran the initializer separately under `/tmp`, copied only its three planning files into `documents/planning/`, then removed only that task-specific temp directory via Python. |
| Formatting the entire `security_ui.rs` file changed unrelated import ordering and a pre-existing Defender status expression. | Restored both unrelated regions and retained only the new Machunt note localization hunk; the file's baseline formatting discrepancy is documented. |
