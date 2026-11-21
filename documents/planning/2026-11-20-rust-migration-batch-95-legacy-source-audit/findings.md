# Findings & Decisions

## Current Tracked Source Counts
- Rust: 772
- JavaScript/TypeScript: 553
- PowerShell: 218, plus 9 `.ps1xml` files
- Python: 3
- Shell: 4
- CMD/BAT: 1
- Swift/C#: 0

These are tracked-file counts, not functional completion rates. Rust counts include vendored/upstream/support sources. All 553 JavaScript/TypeScript files are in `scripts/kudu/upstream`. The three tracked Python files are in `scripts/cCleanerPlus/upstream`; the separate `runtimes/android-cleanad` gitlink checkout contains additional sources not included in the parent repository's file count.

## Research Findings
- The Android CleanAD path is tracked as gitlink commit `ed1cef11e955262caef20a4a90a7c7fe933f816c`, with an existing checkout and origin remote `https://github.com/rddmwmddr/android-ad-cleaner.git`; the parent currently has no `.gitmodules` mapping, so `git submodule status` fails.
- The unified release package explicitly stages selected CleanAD JSON/Markdown configs and Cleaner Plus rule packs; this is not evidence that the original Python UI is called by Rust.
- Kudu TS/JS is retained under `scripts/kudu/upstream`; Rust includes selected JSON rule/resource data and preserves upstream notices. The active upstream Node UI/CLI call graph requires separate verification.
- First-party Windows PowerShell modules, build/release scripts, bundled PowerShell runtime resources, and Win11Debloat upstream files need call-site classification before removal.
- The Cleaner Plus Python main program and two Python tests remain, while most page/provider features have Rust counterparts; central documentation still identifies unreviewed session diagnostics and legacy reachability work.

## PowerShell Caller Trace (Preliminary)
- The supported Windows build path in `README.md` invokes `scripts/BuildRust.ps1 -Action Release`. `scripts/BuildDefenderExe.ps1` and `scripts/release/FinalizeAntiDefenderRelease.ps1` also delegate to `BuildRust.ps1`; that wrapper bootstraps the Rust `build-orchestrator` and forwards actions to it. These are active build/release entrypoints, even though their orchestration logic has largely moved to Rust.
- Current product Rust also preserves a Windows `powershell` chat tool by wiring pinned pi-rust `rpi-tools` into the agent runtime (`Cargo.toml` pins commit `668d7d7b570954715f7781bf22e005ad83d51b2e`). This is upstream runtime functionality, separate from the repository's first-party PowerShell migration denominator.
- The Rust release manifest excludes `runtimes/powershell/pwsh.exe`, Win11Debloat `.ps1` upstream files, and legacy/archive PowerShell entries. It keeps selected JSON configuration/rule files and license notices. The PowerShell runtime tree is not staged as part of the current release manifest.
- The current tracked PowerShell-family breakdown is 121 files in `scripts/thirdParty`, 54 in `runtimes/powershell` (including 9 `.ps1xml` resources), 19 in `scripts/modules`, 19 in `scripts/diagnostics`, 3 in `scripts/archive`, and 11 elsewhere. This is a path inventory, not a count of active first-party functionality.
- Current non-archived references to the old Defender modules found in this pass are from `scripts/DefenderMaintenance.Tests.ps1` and module-internal imports; the former product runner is only present under `runtimes/backups/legacy`. This suggests a stale implementation/test cluster, but it is not yet safe to delete before mapping Rust parity, hash-manifest entries, and any supported external callers.
- The remaining 553 JS/TS files all live in the Kudu upstream tree. Rust owns a substantial scanner and Material workflow, but `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains `false`; the upstream tree cannot yet be treated as a retired source copy. A newly confirmed YARA rule-source tolerance gap is that pinned upstream `yara-engine.ts` v3.8.0 (`f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`) retries each source after bulk compilation fails, drops invalid files, recompiles the remaining set, and reports per-file errors ([pinned source](https://raw.githubusercontent.com/AdventDevInc/kudu/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/src/main/services/yara-engine.ts)); POSIX Rust currently rejects the entire replacement cache when merged compilation fails, and Windows Rust update validation also rejects the whole bundle. The cloud API returns a flat JSON `rules[{filename,content}]` bundle and declares no dependency metadata; its current contents could not be verified, so absence of cross-file `include` or rule references is unproven. YARA-X 1.22.1's default compiler allows `include` and, without explicit include directories, reads relative to the process working directory. The upstream per-file fallback compiles content strings but does not provide the filename as a source origin. Any Rust fallback must avoid untrusted working-directory reads, preserve the active cache if zero usable rules remain, record bounded diagnostics, and surface a distinct partial-rules warning (the existing `rules_error` means the entire active cache is unavailable). This gap does not justify flipping the full-coverage flag.
- The 3 Python source files all remain under Cleaner Plus upstream. A separate tracked `runtimes/cCleanerPlus/SourceBuildManifest.json` and `scripts/cCleanerPlus/SourceManifest.json` identify upstream v0.8.0 commit `5c3e22139f42de4d816cfab3df68adddde7a4544`; the nested upstream GitHub workflow and Inno Setup installer can build/publish its Windows PyInstaller app. The unified Rust release explicitly filters the entire `runtimes/ccleanerplus` tree and stages only 10 Cleaner Plus config JSON files; no root `.github/workflows` consumer was found, so this standalone upstream product is not in the current OSXUtility Rust release path. Rust scheduled-cleanup code recognizes legacy exe/Python task commands for migration and emits Rust task commands. Root verified the checked-out EXE and Qt DLL are 132/133-byte Git LFS pointers whose LFS object OIDs match the corresponding manifest hashes; they are not runnable binaries in this checkout. The manifest says Python 3.14.7 while the nested workflow pins Python 3.11, which needs provenance reconciliation. Before removing it, decide whether this separate upstream release remains supported; if yes, compare its user-visible workflows with Rust and migrate any still-required gap.
- Android CleanAD is a separate pinned Git tree (gitlink `ed1cef11e955262caef20a4a90a7c7fe933f816c`), not part of parent `git ls-files` source counts. The checked-out catalog records 38 recipes across 35 model directories; its existing audit still reports 301 unsupported steps and zero executable Rust actions. The parent has no `.gitmodules`, and `git submodule status` fails for this path, so clone reproducibility is also unresolved.
- Tracked-file recount after Batch 93 commit `e5f8c885`: Rust 772, JS/TS 553, PowerShell 218 plus 9 `.ps1xml`, Python 3, shell 4, and CMD/BAT 1. No percentage is inferred from these counts.
- The one shell scanner under `OSXUtility/Resources/machunt.sh` is no longer launched or bundled by the Rust desktop app, which has native collectors and report export. `ThirdPartyNotices.md` still identifies its standalone `--deep` and text/JSON/HTML report workflows as retained. The three shell scripts under Kudu are upstream packaging/smoke-test files; `pwsh-preview.cmd` belongs to the bundled PowerShell runtime tree.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Trace package staging and runtime process invocation separately. | A retained upstream source copy or a release resource does not prove it executes in the Rust app. |
| Treat the uninitialized submodule mapping as a repository reproducibility gap to report. | The current checkout contains the source tree, but new clones cannot initialize its gitlink through standard submodule commands. |
| Treat the retained standalone Machunt CLI/report workflow separately from the Rust app scanner. | The native app no longer runs or bundles the script, but the repository still documents standalone flags as retained behavior. |

## Source-Family Classification
| Source family | Current role | Migration/cleanup gate |
|---------------|--------------|-----------------------|
| Kudu JS/TS upstream | Retained source and parity reference; selected Rust config/rule data is packaged. | Finish the mapped upstream feature gaps and independently review parity before retiring source; scanner full-coverage flag remains false. |
| Cleaner Plus Python upstream | Main UI/tests are not staged as executable release payload; selected rule/config data is copied into the Rust release. | Complete remaining page/session diagnostics and workflow audit, then keep required rule data/license provenance while removing only proven dead Python code. |
| Android CleanAD gitlink | External pinned upstream checkout; Rust release carries selected config/docs, not the Python recipe runtime. | Map all 38 recipes/301 steps to safe Rust actions (currently zero), validate device behavior, and repair gitlink initialization metadata before considering cleanup. |
| PowerShell build wrappers | Supported Windows entrypoints delegate into the Rust build orchestrator. | Replace remaining bootstrap/user-facing wrappers with a documented Rust/Cargo path before deleting them. |
| PowerShell runtime/modules | Bundled runtime candidate and legacy modules; the current Rust release excludes the bundled runtime tree, while an upstream pi-rust PowerShell tool remains available on Windows. | Establish whether the bundled runtime is reachable independently of system PowerShell; separate product requirements from archived/test-only modules and verify callers/licenses. |
| Machunt Bash upstream | Rust app scanner/export no longer invokes or bundles it; standalone CLI/deep/report workflow remains documented. | Port the remaining standalone workflow to Rust and retain MIT notices before deleting the script. |
| Kudu shell/preview command scripts | Upstream installer/smoke scripts and PowerShell runtime preview helper. | Retire only with their corresponding upstream/runtime packaging paths, not as app behavior. |

## Open Questions
- Which PowerShell modules are invoked by supported user workflows versus only build/release/compatibility paths?
- Which Kudu source files remain necessary as data, license/provenance records, or parity reference after Rust coverage?
- Which supported build/installer workflow publishes `runtimes/cCleanerPlus`, and which Cleaner Plus features still execute from its Python/PySide6 payload versus the unified Rust app?
- Can the SQLite-backed macOS quarantine cleanup be migrated only after an identity-anchored custom VFS is designed and reviewed? The Batch 96 audit found that the current path-based `rusqlite` API cannot prove the opened database is the scan-time inode or safely anchor its WAL/SHM/journal sidecars.

## Revalidation (2026-11-21)
- The preceding YARA source-tolerance finding is superseded. Commit `ddc1584b` (Batch 104) added the shared `compile_rule_sources_with_fallback` path and connected it to both the Windows YARA worker and the POSIX updater. Each platform disables untrusted include resolution, compiles the accepted source set after per-source recovery, persists bounded diagnostics, and marks partial rule coverage. The current Kudu full-scan coverage flag remains false for unrelated outstanding parity and validation work.
