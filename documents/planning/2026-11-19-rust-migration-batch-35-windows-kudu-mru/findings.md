# Findings & Decisions

## Requirements
- Continue the active full-project Rust migration and preserve feature parity across supported platforms; this batch alone does not complete the migration.
- Port the verified Windows Kudu registry MRU behavior into Rust and keep old first-party language code only until parity and reachability reviews permit cleanup.
- Preserve safe registry access, bounded results, useful partial results, and Simplified Chinese, Traditional Chinese, and English UI.
- Do not add or run tests unless explicitly requested. Compilation and focused static/format checks remain available.

## Research Findings
- Correction: Machunt unified-log triage is already implemented and pushed in `ed636dcc` (`feat(migration): add Machunt unified log triage`). Current Rust source has `scan_with_options`, a manual opt-in, a bounded unified-log module, partial-result notes, and three-language UI strings. The initial batch choice was stale and no duplicate code was written.
- The actual upstream feature is Kudu Windows privacy-trace removal, not a standalone scanner: `scripts/kudu/upstream/src/main/services/privacy-traces-windows.ts` defines eight registry lists (RecentDocs, RunMRU, TypedPaths, WordWheelQuery, OpenSavePidlMRU, LastVisitedPidlMRU, Map Network Drive MRU, and RDP Default) plus direct Recent/Office shortcut cleanup.
- Upstream is intentionally selective: it deletes only matching value names/types; RecentDocs/OpenSave subkeys are eligible only when they contain direct MRU values and no nested keys or unrelated values; jump lists, ShellBags, UserAssist, Timeline, Recall, and clipboard history remain out of scope.
- The existing Rust source search found general registry cleaner/backup code but no privacy-trace module under app-platform-windows. The material Kudu privacy-traces panel already exists in Rust, so inspect its provider contract/registration before implementing.
- Upstream tests require snapshot/query and export-backed backup before deletion, remove ordering values last, keep ordering if any entry deletion fails, abort if export fails/empty, do nothing without backup on an empty list, seal backup bytes, and retain a bounded recent backup set. Revalidation behavior must be confirmed in the live service code.
- The unified Rust privacy-trace panel initially stored `Arc<PosixKuduPrivacyTraces>`; this batch replaced that concrete dependency with a shared `KuduPrivacyTraceProvider` contract and wires a native Windows registry provider. Candidate IDs remain opaque, and only localized categories/counts reach the Material list.
- The upstream registry scanner invokes `reg query <key> /s` with 15s/32MiB caps, builds a strict deletion plan using value name and registry type, then exports the key (30s) before writes. The Rust path strengthens this by recapturing the full typed list after export and comparing it with the reviewed snapshot, then re-reading each target immediately before deletion and checking the list again before removing ordering metadata.
- POSIX provider state is held privately in memory behind a scan ID and opaque candidate IDs; files are opened descriptor-relatively without following symlinks and revalidated before truncate/delete. Its public rows expose only kind and size, never paths. A Windows extension should keep registry contents and paths out of labels/logs and use opaque IDs with a bounded in-memory snapshot.
- Core backup policy already classifies `privacy-traces-backup-*` and allows only `HKEY_CURRENT_USER\SOFTWARE` for `RegistryBackupSource::PrivacyTraces`. The provider now exposes a dedicated allow-listed key-export operation, stores a SHA-256 seal under the current user's HKCU Kudu key, and publishes the backup before mutation. Recovery Centre continues to mark registry import as administrator-required.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Do not duplicate the Machunt deep scan. | It is already implemented in native Rust and integrated with the manual UI. |
| Keep Windows Recent/Office `.lnk` cleanup out of this slice. | It is already reachable through the Rust App Space route; only the eight registry MRUs remain open here. |
| Add a shared `KuduPrivacyTraceProvider` model/trait in app-core and adapt the existing POSIX provider without changing its filesystem identity protections. | The Material panel is shared while each OS keeps a native provider. |
| Extend the existing Kudu backup store with per-user HKCU seals for privacy-trace backups; leave registry import under the existing administrator-only Recovery Centre flow. | Normal users can back up and clean their own HKCU data. The seal protects against accidental or mismatched-file changes, not a compromised user account. |
| Snapshot registry values with their exact type and bytes, compare after backup, and revalidate immediately before deletion. | UI scan and backup windows must not authorize deleting values changed by Explorer or another application. |
| Delete recognized entry values and eligible leaf subkeys first, ordering values last, retaining order on any earlier failure. | Preserves a coherent list after partial failure and matches Kudu's ordering contract. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The Windows GNU Rust standard library is absent, so the Windows-only provider and backup adapter cannot be target-compiled here. | Ran the locked offline macOS host check and focused static checks; recorded that Windows compilation and runtime behavior remain unverified. |

## Resources
- `OSXUtility/Resources/machunt.sh` and `runtimes/app-unified/src/features/security/machunt_audit/unified_log.rs` (verified existing implementation)
- Prior Windows MRU contract notes from the migration audit; revalidate every source path before implementation.
