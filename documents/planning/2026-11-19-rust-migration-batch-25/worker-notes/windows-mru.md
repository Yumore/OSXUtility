# Windows Kudu MRU / Jump List Audit

## Result

No Windows registry-MRU code change is safe in this lane. The current Rust registry backup and cleanup APIs do not provide all of the required non-elevated HKCU restore, live list-identity revalidation, and per-list partial-failure semantics. Jump Lists are explicitly excluded by the Kudu upstream safety policy, so they are not a migration target.

## Source behavior

The in-repository Kudu upstream is v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT-licensed, as recorded in the migration demand.

- `scripts/kudu/upstream/src/main/services/privacy-traces-windows.ts:83-155` defines eight HKCU groups: RecentDocs, RunMRU, TypedPaths, WordWheelQuery, OpenSavePidlMRU, LastVisitedPidlMRU, Map Network Drive history, and RDP `MRU0..MRU9`. RDP server keys containing usernames/certificate hints are deliberately excluded.
- The pure planner at `:231-255` restricts values by name and registry type. For two lists it deletes only direct leaf subkeys whose values are all recognized MRU/order values; unrelated values and nested keys are preserved.
- Scanning at `:388-410` exposes one `PrivacyTrace` per list with the candidate count. Cleanup re-queries the registry and rebuilds the plan (`:265-277`, `:358-364`) before creating a backup. This is a fresh re-plan, not a comparison with a captured scan fingerprint.
- `backupMruList` at `:316-350` refuses to continue on an empty/failed export. An elevated/private-temp path permits a sealed Recovery Centre backup. Without that path it writes an unsealed `.reg` copy for manual import only.
- Cleanup at `:366-384` removes values and safe leaf sub-lists before the order value. It deletes `MRUList`/`MRUListEx` only if every earlier deletion succeeds; on any failure it keeps the ordering value and reports a partial failure.
- The source explicitly excludes `Recent\\AutomaticDestinations` and `Recent\\CustomDestinations` because those Jump List stores also contain pinned items (`:15-28`).

## Existing Rust contracts

- `runtimes/app-core/src/features/system/kudu_registry_backup.rs:112-125` exposes only the generic cleaner backup call over `RegistryEntry` values; it has no MRU-list grouping or privacy-trace backup operation.
- `runtimes/app-platform-windows/src/features/system/kudu_registry_backup.rs:167-190` rejects `create_cleaner_backup` unless the process is elevated. `restore_backup` also rejects non-admin callers at `:931-936`. Therefore, although HKCU keys fit the targeted registry export scope, the current Rust contract cannot perform an unprivileged backup-and-restore flow equivalent to upstream's unsealed manual-import fallback.
- `runtimes/app-platform-windows/src/features/cleanup/kudu_registry_cleaner.rs:304-356` resolves selected scan IDs from saved sessions and runs per-entry fixes after a backup. `resolve_selected_entries` at `:390-405` checks only that the ID exists in a saved session and was marked selected; it does not re-query current MRU type/data or compare a list fingerprint before mutation.
- Generic `DeleteValue` at `:2404-2438` invokes `reg delete` using the cached key and value name. There is no MRU-specific atomic/group operation, and `fix_selected` continues through individual failures (`:327-350`); it has no contract that defers the order value until all entries/subkeys in that same list succeed.
- The unified UI currently says Recent shortcut cleanup leaves registry MRU and Jump Lists unchanged (`runtimes/app-unified/src/features/cleanup/app_space.rs:1452-1466`). The existing path is file-based, not a registry provider.

## Safe next integration boundary

A future Rust slice needs a dedicated per-list candidate and cleanup contract: enumerate only allow-listed value names/types; retain a bounded list snapshot; re-query and reject any changed group immediately before mutation; create a verifiable, restorable backup for HKCU without requiring elevation or clearly expose the same limitation as a blocked action; delete only recognized values and safe leaf subkeys; and remove the order value only after every prior deletion succeeds. It should report partial results at list granularity. Do not route Jump List directories through a generic directory cleaner.

## Validation

This was a source/interface audit only. No code was changed, and no build, test, registry operation, Windows runtime check, or UI check was run.
