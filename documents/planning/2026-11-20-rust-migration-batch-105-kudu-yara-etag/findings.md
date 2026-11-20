# Findings & Decisions

## Requirements
- Implement the missing Kudu rule-update HTTP 304/version-header transport optimization in the Rust Windows provider. POSIX already implements this behavior.
- Preserve the user's explicit manual refresh policy; do not reintroduce startup or periodic update checks.
- Treat the cached server version as bounded request metadata. Continue verifying the complete downloaded bundle against the advertised SHA-256 before filtering or compiling it.
- A 304 may reuse only the validated active cache and must not alter last-known-good data. Old Windows metadata must remain readable.
- Do not modify the unrelated pre-existing `release_package.rs` worktree change.

## Research Findings
- The pinned upstream uses `X-Kudu-Rules-Version: <cached version>` and treats HTTP 304 as a successful no-change result.
- The Windows gap review records that the Rust Windows request lacks conditional update optimization; this is independent of whether rule contents changed.
- POSIX already loads its active cache, sends `X-Kudu-Rules-Version`, and returns the active cache on HTTP 304. Do not duplicate this implementation.
- The Windows updater currently calls `download_kudu_yara_rule_bundle(cancellation)` without a current version. Its helper calls `http_get` without request headers and rejects every status outside 200–299, so 304 currently fails.
- The Windows updater downloads before it loads and validates current cached sources/metadata. Load and validate the active cache first; only its validated metadata version may be sent.
- Existing Windows metadata already persists `version`, `updated_at`, full bundle SHA-256, and optional Batch 104 compilation summary. No extra ETag field is needed.
- Windows uses the existing WinHTTP `http_get` helper; it already returns non-2xx status without reading a body, so 304 can be surfaced without treating it as a transport failure. The helper currently has no optional request-header parameter.
- The upstream also sends `Accept: application/json`; the Windows Kudu request now includes that header alongside the optional version header, while unrelated generic downloads pass no extra headers.
- The locked Cargo registry binding for `windows` 0.62.2 defines `WinHttpSendRequest` with `Option<&[u16]>` headers and uses the supplied UTF-16 slice length, matching the conditional header argument shape.
- `load_rule_sources` validates regular non-reparse files and calls `validate_rule_cache_metadata`; it is the existing path to establish whether the active cache can safely supply a version.
- Batch 104 added partial compilation summary fields to POSIX and Windows cache metadata. This batch must not weaken summary/count validation or invalidate older metadata.
- The worktree contains an unrelated formatting-only edit in `runtimes/app-integration/src/features/release/release_package.rs`; keep it out of this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve the explicit update entrypoint and add the conditional version header only to the Windows request. | This adds no automatic network access and avoids duplicating existing POSIX behavior. |
| Reuse the already validated cached bundle version as the request validator; do not add an ETag field. | Pinned upstream uses the explicit version header rather than an ETag, and the cached version is already persisted. |
| Accept 304 only when active cache metadata and source content have already been validated. | A validator cannot substitute for integrity verification or create a cache from nothing. |
| Keep redirects disabled for the fixed Kudu endpoint and preserve SHA-256 validation for 200 responses. | Conditional requests must not weaken the existing trust boundary. |
| Add an optional bounded header only to the fixed Kudu helper; leave generic HTTPS callers unchanged. | The existing WinHTTP helper serves unrelated update flows that should retain their current request semantics. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial Batch 105 scope assumed ETag and POSIX work, but POSIX already implements the version header and 304 behavior. | Narrowed the batch to the remaining Windows gap and recorded the verified POSIX behavior. |
| A planning patch used stale table context and failed twice before updating the findings file. | Re-read the generated/current file and rewrote the findings with a quoted here-document. |
| Running rustfmt on `app-platform-windows/src/lib.rs` recursively reordered unrelated module/export declarations. | Restored its unrelated changes and kept only the new export; the file already has unrelated formatting differences, so its full-file rustfmt check remains non-clean. |

## Resources
- `scripts/kudu/upstream/src/main/services/yara-rules-store.ts`
- `runtimes/app-unified/src/features/security/posix_kudu_yara.rs` (existing conditional-update reference)
- `runtimes/app-integration/src/features/security/kudu_malware_scan.rs`
- `runtimes/app-platform-windows/src/features/network/hosts_update.rs`
- `documents/demands/20261104-Windows功能缺口审查与正版授权整合实施计划.md`
