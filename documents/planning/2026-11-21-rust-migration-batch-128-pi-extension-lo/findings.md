# Findings & Decisions

## Requirements
- Surface Pi extension loader diagnostics for initial startup, session fork, and extension/resource reload in the Rust Material app.
- Preserve guarded loading: extension/resource preflight, trust and approvals, action bridge, resource leases, and lifecycle behavior must keep using `rpi-cli`'s established high-level pipeline.
- Keep the existing upstream-facing `prepare_extensions` and `reload_extension_resources` APIs functional for other callers.
- Bound and sanitize untrusted diagnostic text and localize all UI labels in Simplified Chinese, Traditional Chinese, and English.
- Record the upstream repository, pinned revision, MIT license, and local patch in `LICENSES/ThirdPartyNotices.md`.
- Preserve the pre-existing user modification in `runtimes/app-integration/src/features/release/release_package.rs`.

## Research Findings
- The active app-agent startup calls `cli::session::prepare_extensions` before `build_prepared`; the loader currently returns only `PreparedExtensions`, while `rpi-extensions::PluginDiagnostics` already accepts warnings and unsupported registrations.
- The pinned `rpi-cli` revision is `668d7d7b570954715f7781bf22e005ad83d51b2e` (pi-rust 0.24.0, MIT). Its guarded `prepare_extensions` uses `NullDiagnostics` for selected-resource loading, and its regular loader helper constructs `NullDiagnostics`.
- `reload_extension_resources` also reaches that no-op loader helper, so reload diagnostics are discarded as well.
- Existing app-agent `ChatResourceReloadResult` already carries `had_warnings`, `had_errors`, and `details`; existing UI renders those details. `ChatEvent::Ready` and `SessionForked` carry extension/theme data and can carry a separate loader-diagnostics list.
- Both startup and fork use `prepare_extensions`; reload creates `ChatResourceReloadResult` from `ReloadOutcome`. The Material chat header supports a warning card, and the resource panel already has a collapsible diagnostics section.
- The pi-rust workspace package metadata for `rpi-cli` is version 0.24.0, edition 2021, rust-version 1.88, MIT, authored by BigFish. Its crate manifest inherits metadata and several workspace dependencies, so the vendored manifest must preserve those values and dependency requirements explicitly or through root workspace declarations.
- Diagnostics from loader callbacks are plugin supplied. The app boundary will cap the number and length of messages and remove control characters before putting them on the UI event channel.
- The initial vendor patch is in `vendor/pi-rust/rpi-cli`; existing high-level API names remain as wrappers and new `_with_diagnostics` functions pass the supplied sink into the same guarded loader.
- App-agent now has a bounded `PluginDiagnostics` sink, startup/fork event payloads, and structured reload diagnostics. The unified Material chat presents a hideable diagnostics card and a reload details list, with localized labels.
- Independent review found reload diagnostic details could be hidden when they were the only detail; the UI condition now opens the detail disclosure for loader diagnostics alone.
- Final source comparison confirms all vendored `rpi-cli` files match the locked upstream revision except its manifest and `src/session.rs`; the original public APIs remain available as no-op wrappers.
- The app integration preserved trust/approval checks, exact-resource preflight, resource leases, action bridge construction, and extension session lifecycle by threading the sink through the existing high-level functions.
- The first app-agent compile found an upstream direct CLI call to the old `load_extensions` signature and missing diagnostic type re-exports. The internal helper now retains its old wrapper, and the public diagnostic types are re-exported from the correct modules.
- No OSXUtility-specific durable decisions were found in `~/.codex/memories/MEMORY.md`.
- Worktree baseline: HEAD `eb163a718c1055b10e83f48f01e59125411b1484`; only the user-edited release package file was modified before this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Vendor only upstream `crates/rpi-cli` at the pinned revision and use Cargo's package patch mechanism. | The API seam is in `rpi-cli`; the extension registry itself already supports a pluggable diagnostics sink. |
| Keep previous public methods as wrappers using `NullDiagnostics`; add `_with_diagnostics` variants for app-agent. | Preserve callers while making diagnostics available without creating a second loader implementation. |
| Report startup/reload messages through app-agent event/result fields, and show them via a dismissible Material warning surface. | Diagnostics should be visible and actionable without conflating them with extension theme parsing messages. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| An initial combined source dump was truncated and a guessed `diagnostics.rs` path did not exist. | Re-read smaller ranges and found `PluginDiagnostics` in upstream `rpi-extensions/src/lib.rs`. |
| A broad patch did not match the long Windows dependency line in root `Cargo.toml`. | Reapplied the Cargo patch insertion at a stable `[profile.release]` boundary. |
| Initial compile found the upstream CLI's direct loader call would break if its helper signature changed. | Preserved that helper signature as a `NullDiagnostics` wrapper and introduced a separate diagnostic-aware helper for app startup/reload. |
| Initial app-agent compile found diagnostic structs were imported/re-exported from the wrong module. | Import from `extension_diagnostic` and re-export the public types from their defining modules. |

## Resources
- Upstream source: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`, crate `crates/rpi-cli`
- Local integration: `vendor/pi-rust/rpi-cli/src/session.rs`
- Existing attribution: `LICENSES/ThirdPartyNotices.md` and `LICENSES/third-party/pi-rust-MIT.txt`
