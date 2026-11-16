# Task Plan: Migrate Remaining OSXUtility Swift Features to Rust

## Goal
Move all remaining first-party Swift product behavior in `OSXUtility/` to the existing Rust application, retire those Swift sources after parity and reference checks, and leave Cleaner Plus Python plus third-party vendor/toolchain code out of scope.

## Next Step
Delivery complete; preserve the compile and macOS runtime limits in the final report.

## Current Phase
Phase 8

## Phases

### Phase 1: Requirements & Approved Design
- [x] Confirm scope and approved architecture design
- [x] Record constraints and existing Rust module ownership
- [x] Add and self-review the local migration design record
- **Status:** complete

### Phase 2: Repository Inventory & Safe Baseline
- [x] Inventory the 31 first-party Swift files, ten `.lproj` resources, and current project/workspace layout
- [x] Check the scoped staged/worktree diff before the first Rust edits; preserve pre-existing resource/entitlement edits, Swift mode-only edits, and two untracked Rust files
- [x] Confirm Cleaner Plus and third-party sources remain out of scope
- **Status:** complete

### Phase 3: Monitoring & Shared Services
- [x] Compare memory, process history, swap pressure, menu-bar memory, selected metrics, and virtual network interfaces
- [x] Align the verified Rust snapshot/history calculations while retaining non-macOS fallbacks
- [x] Preserve the Swift MacPorts install queue through bounded atomic Rust state and legacy CFPreferences import
- [x] Add a bounded durable Rust operation log and wire menu-bar settings and MacPorts queue updates
- [x] Wire MacPorts operations, Homebrew and App Store actions, installed-app update checks, Sparkle stages, and memory alerts/actions to the durable log
- [x] Map the shared workspace URL-opening call site to the Rust URL action
- **Status:** complete

### Phase 4: Automation
- [x] Finish threshold, cadence, cooldown, purge, alert/action history and persistence parity audit
- [x] Preserve the one-time legacy `BeagleX.*` import and complete Rust cutover
- [x] Remove Automation Swift sources once all consumers are mapped
- **Status:** complete

### Phase 5: Applications
- [x] Finish installed-app scan, Homebrew cask/formula, MAS, Sparkle update and install workflow audit
- [x] Add app-linked App Store update matching to the Rust application workflow
- [x] Preserve all ten legacy localizations through Rust language selection and translation lookup
- [x] Close remaining verified gaps in the current Rust application/package boundaries
- [x] Remove Applications Swift sources after call-site and behavior checks
- **Status:** complete

### Phase 6: MacPorts
- [x] Recheck queue import/persistence as part of the full MacPorts cutover
- [x] Finish operation, source, credential, inventory/search and console behavior mapping
- [x] Remove MacPorts Swift sources after the Rust package UI owns the workflows
- **Status:** complete

### Phase 7: Final Verification & Delivery
- [x] Retire the 31 mapped Swift source files after the repository reference scan
- [x] Run targeted Rust formatting checks and attempt the macOS-target Cargo compile with an isolated toolchain; record host linker constraints
- [x] Confirm zero Swift product sources or Swift build-manifest references remain under `OSXUtility/`
- [x] Independently review the complete diff and exclude unrelated user changes
- [x] Update local migration progress documentation and report platform/runtime limits
- [x] Restore Homebrew PTY output streaming and legacy progress-line behavior for install, upgrade, uninstall, and metadata update commands
- [x] Preserve the legacy Cask `--force` install flag, operation labels, last-line failure text, and durable console-line logging
- [x] Surface bounded command output in the existing Activity task history
- [x] Correct third-party notices that still refer to retired Swift files or unreachable catalog search
- [x] Translate the new Activity output label in all seven additional supported languages
- **Status:** complete

### Phase 8: Delivery
- [x] Update local migration progress documentation
- [x] Report migrated scope, checks, and platform/runtime validation limits
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Audit behavior and references before porting | Existing Rust already owns many Swift-era features; avoid duplicate implementations and unsafe deletions |
| Migrate in approved slices: Monitoring/shared data, Automation, Applications, Packages | Preserves the agreed dependency order and keeps each cutover reviewable |
| Leave Cleaner Plus Python and vendored/toolchain sources outside this goal | Explicitly narrowed by the user |
| Keep swap-growth pressure as a fallback when exact swap rates are unavailable | Maintains existing cross-platform Rust behavior while matching Swift's exact macOS swap-out trigger |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| `git status` and `git diff` on the network-backed workspace did not return within the initial wait | Scoped status eventually completed and identified preserved resource/entitlement edits, Swift mode-only edits, two existing untracked Rust files, and this task's Rust changes; keep future scans scoped |
| Findings update patch did not match the existing paragraph context | Read the current findings lines and reapplied the addition against the exact existing text |
| A `functions.exec` source-audit script had a JavaScript syntax error | No nested commands ran; corrected the orchestration script and then completed the read-only inspection |
| Windows host linker prevents Cargo build scripts from linking | Rust LLD is available but Windows SDK import libraries are absent; record compilation as unverified |
| Cargo initially inherited the workspace parent's blocked Tsinghua mirror; the direct-source retry then failed at the missing Apple target standard library and GNU Coreutils `link.exe` | Retried from outside the mirrored workspace with HTTP multiplexing disabled; dependency download completed, but the host toolchain still cannot compile the macOS target |
