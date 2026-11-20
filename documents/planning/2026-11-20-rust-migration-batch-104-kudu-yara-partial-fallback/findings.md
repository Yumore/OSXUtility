# Findings & Decisions

## Requirements
- Match pinned Kudu v3.8.0's behavior: bulk compile first; if compilation fails, validate each source independently, exclude invalid files, recompile valid sources, and report file-scoped errors.
- Apply the behavior consistently to Rust POSIX and Windows Kudu rule update paths.
- Preserve SHA-256 verification of the complete downloaded bundle before platform filtering/compilation; retain platform-specific file filtering, cancellation, private staging, and atomic activation.
- If there are no usable rules or final combined compilation fails, do not replace the active cache. Expose partial coverage as partial rather than full success and bound error output.
- Do not modify unrelated existing `release_package.rs` user change.

## Research Findings
- Pinned upstream source is Kudu `scripts/kudu/SourceManifest.json` v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT.
- Upstream `yara-engine.ts` first compiles merged sources; after failure it compiles each file separately, records the filename and first diagnostic line for failures, then recompiles all valid content. It leaves loaded count at zero if no valid source or final merge compile fails.
- Shared `app_core::kudu_malware_rules::validate_rule_bundle` validates metadata, resource/path bounds, duplicate filenames, and SHA-256 over every upstream rule before adapters compile. Do not weaken or rewrite this validation when adding fallback.
- Rust has distinct POSIX `PosixKuduYara::update_rule_cache` and Windows `KuduMalwareScanService` update paths. The current exact compile/manifest semantics need inspection before changing activation or status data.
- POSIX currently platform-filters then concatenates all applicable source content and calls `yara_x::compile` once. Any syntax failure returns before a cache stage is activated. Its active cache retains and re-hashes all original sources plus a separately hash-checked compiled `.yarc`, with both source and compiled counts in the manifest.
- Windows updater validates the SHA-256 first, stages the original source files, then passes all Windows-applicable sources concatenated to a single `compile-kudu-validate` worker call; one compile error rejects activation. The Windows scan separately passes concatenated applicable rules to `compile-kudu-scan`; its worker disables YARA includes and currently emits only an aggregate error count.
- Windows scan already converts a positive compiler diagnostic count into an incomplete/partial scan warning, so the new fallback must report excluded-file diagnostics through this existing bounded worker protocol and must not silently present a partial rule set as complete.
- Windows active cache keeps original source files and verifies their advertised full-bundle SHA-256. Preserve those full sources and their digest; do not replace the cache with only a filtered subset.
- The Windows scan worker currently receives one concatenated `kudu-rules.yar`; its stdout count protocol is intentionally strict and scan code already marks a positive count partial. To identify invalid sources safely, the private workspace should stage platform-filtered source files separately, retain the existing count-only stdout line, and write bounded filename/first-line diagnostics to stderr under a versioned prefix.
- The Rust Material Kudu panel currently displays only source file count, version, hash prefix, and changed/current status from `KuduMalwareRuleUpdateResult`. Extending the shared result with optional compiled-source count plus bounded rejected-source diagnostics enables an explicit localized partial result in the existing UI.
- Windows update validation and scan already use a private temporary workspace, signed internal worker, strict output bounds, and atomic source-cache activation. The fallback should run inside that worker instead of spawning a separate process per source.
- Existing worktree contains an unrelated pre-existing formatting change in `runtimes/app-integration/src/features/release/release_package.rs`; keep it untouched and outside Batch 104.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve the hash over the original, unfiltered bundle and generate a separate compiled-count/partial diagnostic result. | The source digest authenticates the update payload, not the compiler's accepted subset. |
| Keep partial rule data in private staging until the filtered set compiles and verifies nonempty. | Failed or empty updates must leave active rules usable. |
| Use one shared app-core fallback selector driven by a compiler callback, with Windows staging source files in a private directory for the signed worker. | This shares ordering, bounded diagnostics, and fallback semantics across platforms without moving YARA-X or worker resource boundaries into app-core. |
| Preserve the count-only stdout diagnostic protocol and add bounded file diagnostics on stderr. | Existing scan status parsing expects an exact stdout record; a separate versioned stderr record adds detail without invalidating that contract. |
| Keep the full source SHA-256 separate from the compiled-source summary, and default new manifest/result fields for old caches. | Existing POSIX/Windows caches must remain readable while partial compilation does not alter the authenticated source bundle. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `scripts/kudu/upstream/src/main/services/yara-engine.ts`
- `runtimes/app-core/src/features/security/kudu_malware_rules.rs`
- `runtimes/app-unified/src/features/security/posix_kudu_yara.rs`
- `runtimes/app-unified/src/features/security/posix_yara_scanner/posix_yara_maintenance.rs`
- `runtimes/app-integration/src/features/security/kudu_malware_scan.rs`
- `runtimes/app-integration/src/features/security/yara_scan.rs`
- `runtimes/app-platform-windows/src/features/network/hosts_update.rs`
