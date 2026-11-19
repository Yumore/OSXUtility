# Task Plan: Rust Migration Batch 45 - macOS Quarantine History Preview

## Goal
Expose a macOS-only, read-only count of `LSQuarantineEvent` rows in the existing Kudu Privacy Traces Material page, following the tracked Kudu v3.8.0 preview behavior. Do not modify the database or expose event contents.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm upstream path, query, visibility rules, and current Material provider boundary.
- [x] Design a read-only, no-follow, bounded SQLite access path with cancellation and no event-detail exposure.
- [x] Determine how to represent a non-cleanable summary without enabling selection or deletion.
- [x] Identify existing demand/logger records to update.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep the quarantine database summary macOS-only and separate from deletable file candidates.
- [x] Ensure absent, empty, locked, unreadable, or invalid-schema databases produce no candidate rather than failing other trace scans.
- [x] Ensure clean_selected cannot act on the summary ID.
- **Status:** complete

### Phase 3: Implementation
- [x] Add bounded read-only SQLite row counting for the expected table.
- [x] Add a non-selectable, localized Material summary entry.
- [x] Keep database deletion and WAL checkpoint behavior out of scope.
- **Status:** complete

### Phase 4: Verification & Review
- [x] Run focused formatting, localization/static checks, `git diff --check`, and planning validation.
- [x] Run a locked offline macOS host Cargo check after checking for existing Cargo jobs.
- [x] Independently review file identity, SQLite open flags, sidecars, cancellation, failure isolation, and UI selection paths; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing cross-platform demand/log records.
- [x] Create one issue-specific commit after review and push under standing user authorization.
- [x] Verify local/remote state and complete this plan.
- **Status:** complete

## Decisions
| Decision | Rationale |
|----------|-----------|
| Implement only the upstream download-history row-count preview. | It provides a useful parity increment without claiming the unsafe database cleanup path is migrated. |
| Keep the summary non-selectable and outside the POSIX cleanup cache. | Existing cleanup confirmation is for deletable files; database mutation requires a separate descriptor-anchored SQLite/VFS and WAL recovery contract. |
