# Findings & Decisions

## Requirements
- Continue the active project-wide Rust migration and retain the unified egui + Material UI, three theme modes, and Simplified Chinese / Traditional Chinese / English text.
- The Windows comparison matrix marks WinUtil `WPFTweaksLocation` as missing; this batch must implement a reversible settings path, not a placeholder.
- Pin and attribute upstream values. Do not perform real machine registry writes during this task.
- AGENTS.md requires docs under `documents/`, independent review, and one issue-scoped commit. The user has already authorized pushing the ongoing migration work.

## Research Findings
- Current branch is `main` at `db3bb9a7493bdfcd8fe2b89f96d37ebe8810935f`, equal to `origin/main`; the worktree was clean before this plan was created.
- Current tracked inventory: 742 `.rs`; 553 JS/TS-family; 229 PowerShell-family; 3 Python; 4 shell; 1 CMD; 0 Swift/C#. Counts include upstream/support/build assets and are not a migration percentage.
- Remaining major migration gaps include Android's 38 device recipes (0 executable; 301 mapped source steps still partial), incomplete Kudu and pi-rust parity, and legacy source reachability/cleanup review.
- The Windows comparison matrix identifies WinUtil Location privacy as not implemented. The pinned `config/tweaks.json` has exactly four entries under `WPFTweaksLocation`: service `lfsvc` Disabled (upstream inverse Manual); CapabilityAccessManager `ConsentStore\\location\\Value` is REG_SZ `Deny` (upstream inverse `Allow`); Sensor Overrides GUID `{BFA794E4-F964-4FDB-90F6-51056BFE4B44}\\SensorPermissionState` DWORD 0 (inverse 1); and `HKLM\\SYSTEM\\Maps\\AutoUpdateEnabled` DWORD 0 (inverse 1). It is categorized as an Essential Tweak and appears in the source catalog. These original values are source defaults; implementation should journal actual machine state for recovery.
- Existing Windows privacy UI is catalog-driven and the platform provider resolves actions from the fixed `KUDU_PRIVACY_SETTINGS` catalog. `run_kudu_privacy_operation` also resolves only there, so adding rows to the UI alone would not work. Keep the fixed Kudu list at 57 entries and expose a combined lookup for Kudu plus WinUtil.
- `WindowsKuduPrivacyShield::scan_one` and `operate` match exhaustively on DWORD, REG_SZ, task, and service actions. Kudu services keep the existing prior-type cache; WinUtil `lfsvc` uses the pinned fixed Manual inverse and bypasses that Kudu-only cache. Both paths journal their actual before/after DWORD.
- Recovery uses serde-tagged `KuduRecoveryTarget`; validation currently permits registry DWORD, task enablement, and service start. Windows recovery reads/writes typed DWORD values and can add a bounded REG_SZ target without changing existing entry serialization.
- Recovery key validation previously rejected braces, but the pinned Sensor Overrides registry path contains a GUID in braces. The safe path-character allowlist must admit `{}` so that exact target can be journaled; traversal separators and roots remain constrained.
- The UI iterates `KuduPrivacyCategory::ALL`, so a dedicated `Location` category integrates naturally. Row localization is ID-based in `runtimes/app-unified/src/features/platform/language.rs`; source provenance can be shown on each Material row.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Keep Location definitions separate from the fixed Kudu catalog and add explicit WinUtil provenance. | Prevents conflating distinct upstream contracts and keeps the Kudu inventory accurate. |
| Journal actual prior values and restore them rather than hard-code upstream “original” defaults. | Users may have intentionally customized location settings. |
| Use the dedicated `Location` category as the WinUtil source boundary, with a localized attribution label on those rows. | Avoids adding source metadata to every existing Kudu state object while keeping provenance visible. |
| Do not add `lfsvc` to the four-service Kudu cache allowlist. | WinUtil specifies a fixed Manual inverse; the privacy recovery journal already records the machine's actual prior start value. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `documents/demands/20261104-Windows功能现状与GitHub来源对照表.md`
- Pinned upstream WinUtil commit to verify: `a94bf5d7008ddf87731a476f148c1334cca10ed2` (MIT)
- Pinned upstream file verified from GitHub raw: `config/tweaks.json`, lines 106-141 (MIT)
