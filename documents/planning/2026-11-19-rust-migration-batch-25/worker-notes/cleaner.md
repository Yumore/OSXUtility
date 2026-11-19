# Cleaner Plus parity lane

## Scope reviewed

Compared the legacy `BigFilePage` and its settings differences against the current unified Material cleanup routes. The Python page exposes drive selection, a 50–10,240 MiB minimum, a 50–2,000 result limit, file-name/size/path sorting, optional system/VM image exclusion, select-all, cancellation, and per-file actions (`scripts/cCleanerPlus/upstream/main.py:12167-12440`). Rust's Windows `FullDiskLargeFilesPanel` exposes the same drive selection, scan bounds, sorting, optional-image exclusion, select-all, cancellation, and reviewed per-file disposition (`runtimes/app-unified/src/features/cleanup/full_disk_large_files_panel.rs:182-235,538-627`).

## Result

No safe additive gap was found in this slice. Legacy Cleaner Plus defaults its permanent-delete checkbox on (`main.py:12198,12443-12450`); the Rust route offers Recycle Bin disposition and a separate permanent-delete action that requires the exact confirmation phrase (`full_disk_large_files_panel.rs:696-780`). Do not remove or weaken this Rust confirmation to imitate the legacy default.

The Python Settings page has a horizontal/vertical sidebar-style preference (`main.py:10020-10025`). I did not migrate it because horizontal navigation conflicts with the user's requirement that navigation remain left-aligned. The old stable/beta update feed is a separate Cleaner Plus product feed; the existing migration demand records that OSXUtility has no Windows/Linux feed and installer replacement contract, so it is not safe to wire into this app.

No Rust source or shared localization file was changed; no localization keys are needed. No tests or builds were run, as requested for this lane. This is a bounded static parity review and does not validate GUI behavior or Windows runtime behavior.
