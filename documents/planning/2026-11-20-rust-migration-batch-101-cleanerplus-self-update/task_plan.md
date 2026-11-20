# Task Plan: OSXUtility Self-Update Reachability Audit

## Goal
Expose the existing self-update card through About while preserving macOS signed Sparkle behavior; implement Windows/Linux checking only after the app has an authoritative supported HTTPS release endpoint.

## Next Step
Obtain an authoritative Windows/Linux OSXUtility manifest/release endpoint and channel contract before implementing those platform checks; Gitee's CleanerPlus feed is not an app-update source.

## Current Phase
Phase 3: Windows/Linux endpoint confirmation

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the CleanerPlus v0.8.0 update manifest contract
- [x] Trace current updater UI reachability and persisted preferences
- [x] Check available HTTP/runtime APIs and platform update implementations
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep the signed Sparkle flow unchanged on macOS
- [x] Keep `OSXUtilityUpdatePanel::show` as the About route seam
- [x] Require an authoritative OSXUtility endpoint before implementing Windows/Linux fetches
- **Status:** complete

### Phase 3: Implementation
- [ ] Implement Windows/Linux checks only after the supported app feed, channels, and external link contract are confirmed
- **Status:** pending

### Phase 4: Static Review & Handoff
- [x] Record the unavailable endpoint as a blocker; do not reuse the separate CleanerPlus feed
- [x] Report the About route call signature to the root agent
- **Status:** complete

### Phase 5: Delivery
- [x] Report implementation scope, validation limits, route integration contract, and endpoint blocker
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Do not implement a Windows/Linux fetch until the OSXUtility endpoint is confirmed. | The only referenced Gitee endpoint belongs to CleanerPlus, a separate product. |
| Leave main.rs unchanged in this subtask. | The root agent is integrating route changes after Batch 98 merges to avoid overlapping edits. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
