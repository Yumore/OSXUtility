# Cleaner Plus size-sort lane

## Scope
Trace Python CleanPage size sorting and Rust estimate provider/model/panel. Implement only if estimates can be joined to rule rows with a stable, unambiguous identity and stale/cancelled results are handled.

## Findings
- Python `CleanPage._rule_cache_key()` builds a key from `(name, path, type, normalized pattern)` via `make_rule_key()` (`scripts/cCleanerPlus/upstream/main.py:5998-5999, 10651-10653`). Its estimate map is pruned against the current rules (`10611-10620`); size sorting reads that map and sorts descending by default (`10655-10669`). Clicking the size header switches into descending size sort or toggles direction while already in that mode (`10676-10690`). Sorting affects displayed rows only; `_get_display_entries()` retains source indices and `_sync()` writes rows back by those indices (`10655-10657, 10748-10757).
- The Rust estimate report previously had normalized result paths but no original rule identity, so joining by result path/name/type was not safe, especially for glob rules. The provider now copies `ccleaner_rule_identity(rule)` into each result before normalizing the path. That identity includes the original name, path, kind, and pattern; the manager computes it from the same `CcleanerRule` row.
- The existing estimate panel is the single source for size values. The manager reads the completed or cancelled report through `size_estimates_by_identity()`; this adds no second filesystem scan. Unestimated rules sort as zero and show an empty size cell. The existing report UI displays partial/cancelled details.
- The estimate panel clears the report and advances a generation whenever its rule set changes. If an estimate is active, it is cancelled; a late result or disconnect from the old generation is discarded. User-requested cancellation keeps the same generation, so the panel's completed partial report remains usable, matching the source's incremental estimate behavior as closely as the Rust panel's existing report lifecycle allows.
- The manager's size ordering is transient view state. It preserves persisted manual order and keeps drag/drop and arrow reordering available only in Manual mode. Entering size mode defaults to descending; clicking the size header in another mode selects descending, and subsequent clicks toggle ascending/descending.

## Changes and validation
- Added exact rule identity to `CcleanerRuleSizeEstimate` and populated it for complete, skipped, and missing estimates in the Windows provider.
- Connected the existing estimate report to the rule manager, added the size column and size sort option, and implemented descending default/header direction behavior. No locale source was edited; root owns the `rule_manager_size` and `rule_manager_sort_size` keys.
- Formatted the four directly edited Rust source files with `rustfmt --edition 2021`; `git diff --check` passed. Per task instructions, no build or tests were run. Recommended follow-up: Windows-target compilation plus manual verification of checked/all estimates, ascending/descending header clicks, cancellation, and rule edits invalidating prior values.
- Scope boundary: no changes to cleanup execution, delete confirmation, manual-order persistence, shared localization, or the estimate scan itself.
