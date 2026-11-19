# Findings & Decisions

## Requirements
- Continue the active project-wide migration objective; this batch must not be reported as overall completion.
- Do not run tests unless the user explicitly asks. Keep old language sources until their behavior and reachability are audited.

## Research Findings
- Latest Git-tracked Python inventory is three files, but this includes the Cleaner Plus upstream application and regression tests; tracked file counts are not migration progress.
- Android `status-json` input-injection detection is present in current Rust code despite an older demand note saying it remained unknown: `AndroidStatusSnapshotProvider::collect` maps Xiaomi-family probe results into `input_blocked`, and the CLI serializes the field.
- Windows Kudu's eight HKCU MRU groups are already integrated. Jump Lists are intentionally excluded by upstream due to mixed pinned items and are not a migration gap.
- The current embedded `configs/android-cleanad/recipe-catalog.json` contains 38 recipes; each is `diagnostic_only` with `actions: []`. `AndroidRecipeCatalogProvider` validates that status, and `plan_android_recipe_actions` rejects recipes without complete executable mappings.
- The recipe runner requires exact model/build matching, fixed page identities, source evidence, pre-mutation backup, immediate state recheck, and post-write verification. A source label or partial static extraction is not enough to enable execution.
- `scripts/cCleanerPlus/upstream/main.py` remains tracked with legacy behavior. The existing Rust Activity session-diagnostic sink is available, while prior audit records say many Python background-error call sites remain unmapped; a call-site audit is needed before selecting a diagnostic implementation.

## Batch 67 Source Evidence Update
- The previously reported pi-rust `/history` paging gap is already implemented in current main (`8327603f`); do not repeat it as future work.
- The macOS `LSQuarantineEvent` implementation already provides a read-only aggregate preview. Deletion remains deferred because exact inode binding and safe transaction/sidecar failure semantics are not proven.
- The retained Android upstream checkout is clean at the catalog's pinned revision `ed1cef11e955262caef20a4a90a7c7fe933f816c`.
- The selected `oneplus-PHK110-android15` step `搜索提示词` statically defines a short-circuiting settings-page route, an exact page/activity check, one exact target switch, uniqueness checks, confirmation, and post-write readback. Its shared helpers also define lock/model/build skips, page stability polling, consent-dialog rejection, and failure outcomes.
- Catalog metadata now records those static branch and diagnostic facts and clears only `branch_semantics_unmapped` and `diagnostic_semantics_unmapped` for this step. `page_titles_unverified`, `activity_owner_unverified`, `protection_set_incomplete`, `control_row_binding_unverified`, `protection_snapshot_not_implemented`, `mutation_semantics_unmapped`, `rollback_not_implemented`, and `post_write_readback_not_implemented` remain.
- No Android recipe is executable; this update does not authorize device writes or prove device UI behavior.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Revalidate current code before selecting work; historical notes are leads, not current-state proof. | Avoid repeating completed features from stale demand records. |
| Do not promote an Android recipe from partial source evidence. | The existing runner's exact-build, page-identity, backup, and readback gates protect user settings. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The read-only `cargo run ... android recipe-coverage` command could not start on macOS: `app-cli`'s dependency graph compiles `app-platform-windows`, whose Windows standard-library APIs are unavailable for the host. No Windows target standard library is installed. | Ran structural JSON assertions instead: 38 diagnostic-only recipes, 301 unsupported steps, 0 actions, and the selected step remains partial/unsupported. Recorded the CLI report as unavailable; did not alter the project build graph or install a toolchain. |

## Resources
- `configs/android-cleanad/recipe-catalog.json`
- `runtimes/app-core/src/features/android/android_recipe.rs`
- `runtimes/app-core/src/features/android/android_recipe_runner.rs`
- `runtimes/app-integration/src/features/android/android_status.rs`
- `runtimes/app-cli/src/features/android/android_cleaner_cli.rs`
- `scripts/cCleanerPlus/upstream/main.py`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/loggers/2026-11-08-rust-cross-platform-integration.md`
