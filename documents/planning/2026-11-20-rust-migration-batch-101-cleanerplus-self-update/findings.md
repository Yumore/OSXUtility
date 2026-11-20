# Findings & Decisions

## Requirements
- Make the existing OSXUtility updater reachable from About; preserve macOS signed Sparkle install/relaunch.
- Windows/Linux update checks must use an authoritative OSXUtility HTTPS feed and release/channel contract. Do not guess a feed or reuse another product's endpoint.
- Parent asked this subtask not to edit `main.rs`; it owns the About route integration after its Batch 98 merge.

## Research Findings
- Python v0.8.0 pins `CURRENT_VERSION = "0.8.0"`; its Gitee manifest is the standalone Python CleanerPlus product's update source (`scripts/cCleanerPlus/upstream/main.py:149–150,845–858,14644–14725`). It cannot establish an OSXUtility app update contract.
- Existing Rust `OSXUtilityUpdatePanel::poll` runs in the app update loop, while `Page::About` only renders `about_panel::show`; `OSXUtilityUpdatePanel::show` is not currently reachable. On macOS, updater logic reads the app bundle's Sparkle feed/public key and preserves signed install/relaunch.
- Rust Windows/Linux has no confirmed, supported OSXUtility app-update manifest/release endpoint or channel mapping. Existing `reqwest`, `tokio`, `serde_json`, `url`, and persisted preferences are sufficient plumbing, but do not identify which app artifacts are supported or where they are released. This is the implementation blocker; do not substitute the CleanerPlus Gitee feed.
- About integration contract for `main.rs`: after `about_panel::show(ui, self.theme, self.preferences.language)`, call `self.osxutility_update_panel.show(ui, self.theme, &mut self.preferences)`. If it returns `Some(error)`, report via `self.record_preferences_save_error(&error)`.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Do not implement a Windows/Linux fetch until the OSXUtility endpoint is confirmed. | The only referenced Gitee endpoint belongs to CleanerPlus, a separate product. |
| Keep Sparkle logic behind existing macOS cfgs. | Preserve the current signed macOS update verification and installation flow. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| About route edits overlap with the root agent's Batch 98 integration. | Left `main.rs` unchanged and reported the call signature. |
| No authoritative Windows/Linux OSXUtility release endpoint or channel contract is available in the current project. | Reverted the attempted cross-product integration and left platform update checks pending product/release information. |

## Resources
- `scripts/cCleanerPlus/upstream/main.py`
- `runtimes/app-unified/src/features/applications/osxutility_update.rs`
- `runtimes/app-unified/src/features/platform/user_preferences.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `runtimes/app-unified/src/main.rs`
- The provided Gitee manifest belongs to CleanerPlus, not OSXUtility. The attempted cross-product updater changes and their language keys were reverted; no OSXUtility updater implementation based on that endpoint remains.
