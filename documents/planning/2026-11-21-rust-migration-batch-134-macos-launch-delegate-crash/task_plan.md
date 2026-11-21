# Task Plan: Batch 134 macOS Launch Delegate Crash

## Goal
Fix the SIGABRT on launch caused by replacing winit's `NSApplicationDelegate`, keeping Finder uninstall URL and archive-open behavior, and rebuild a working macOS Release app.

## Next Step
Commit and push the source fix and records.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Reproduce the crash from the installed app and capture the real stderr panic text.
- [x] Locate the crash site in winit 0.30.13 `app_state.rs` and the delegate replacement in `finder_uninstall.rs`.
- [x] Confirm winit 0.30.13 provides no `openURLs:` handler or `open_urls` event to migrate to.
- [x] Confirm `objc2_legacy::ffi` exposes the required runtime functions with matching types.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Choose "install methods on winit's delegate class" over replacing the delegate object.
- [x] Limit source changes to `finder_uninstall.rs` and `main.rs`; add no dependency.
- [x] Preserve all three open handlers and skip selectors a future winit may implement.
- **Status:** complete

### Phase 3: Implementation
- [x] Change `FinderApplicationDelegate::Ivars` to `()`, remove lifecycle forwarding and `new()`.
- [x] Rewrite `install_application_delegate()` to return `Result<(), String>` and install the three IMPs via the Objective-C runtime.
- [x] Update `run_application()` in `main.rs` to drop the retained delegate binding.
- **Status:** complete

### Phase 4: Verification
- [x] `cargo check --locked --offline -p app-unified --bin osxutility-unified` passes.
- [x] Focused Rust 2021 rustfmt check on `finder_uninstall.rs` and `git diff --check` pass.
- [x] Debug binary terminal launch: exit `124` (timeout, still running), zero panics; before fix exit `134`.
- [x] Release rebuild (LTO, 25m 41s) completes.
- [x] Release, packaged `.app`, and installed `.app` binaries all survive a 12-second terminal launch with exit `124` and zero panics.
- [x] `codesign --verify --strict` on the dist bundle and installed app.
- **Status:** complete

### Phase 5: Delivery
- [x] Replace the broken `/Applications/OSXUtility.app` with the rebuilt bundle (backup the old one first).
- [x] Update the master migration ledger, batch records, and workspace daily log.
- [ ] Commit and push the source fix and records.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Do not swizzle or subclass winit's delegate. | Replacing the object is what breaks `ApplicationDelegate::get`; adding methods to its class keeps the instance and its ivars intact. |
| Reuse `declare_class!`-generated IMPs and type encodings. | Avoids hand-written Objective-C method encodings and keeps the existing URL/archive parsing logic. |
| Keep the `_finder_delegate` lifetime binding removed. | Nothing needs to be retained anymore; the delegate object is owned by winit/AppKit. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Crash reports contained no Rust panic text. | Ran the Mach-O binary directly from a terminal with `gtimeout` to capture stderr. |
| `dist/OSXUtility-Unified.app` no longer existed. | The user had moved it to `/Applications/OSXUtility.app`; verified by path in the crash report and matching timestamp/size. |
| `rustfmt --check` on `main.rs` reports whole-file differences. | Pre-existing formatting drift; left untouched, as in prior batches. Only the changed line was reviewed. |
