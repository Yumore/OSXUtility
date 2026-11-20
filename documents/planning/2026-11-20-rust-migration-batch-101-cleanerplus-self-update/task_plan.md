# Task Plan: OSXUtility Self-Update Reachability Audit

## Goal
Expose the existing self-update card through About while preserving macOS signed Sparkle behavior; implement Windows/Linux checking only after the app has an authoritative supported HTTPS release endpoint.

## Next Step
Obtain an authoritative Windows/Linux OSXUtility manifest/release endpoint and channel contract before implementing those platform checks; Gitee's CleanerPlus feed is not an app-update source.

## Current Phase
Phase 5: About route delivery; Windows/Linux endpoint confirmation remains open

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
- [x] Render the existing updater below About content and route preference-save errors to sampled diagnostics
- [ ] Implement Windows/Linux checks only after the supported app feed, channels, and external link contract are confirmed
- **Status:** macOS route complete; cross-platform checks pending release information

### Phase 4: Static Review & Handoff
- [x] Record the unavailable endpoint as a blocker; do not reuse the separate CleanerPlus feed
- [x] Independently review About route integration with the app update poll loop
- [x] Run locked offline macOS host Cargo check
- **Status:** complete

### Phase 5: Delivery
- [x] Record the implemented About route and Windows/Linux endpoint blocker
- [x] Include the completed About route change and planning record in the requested migration delivery
- **Status:** route delivery complete; full updater parity remains open

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Do not implement a Windows/Linux fetch until the OSXUtility endpoint is confirmed. | The only referenced Gitee endpoint belongs to CleanerPlus, a separate product. |
| Keep the signed Sparkle flow unchanged on macOS. | Preserve the current app-bundle feed and signature-verification/install behavior. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
