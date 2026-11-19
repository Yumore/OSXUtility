# Findings & Decisions

## Requirements
- User's standing objective is full Rust migration with egui + Material UI, three locales, and platform differences handled by build/runtime detection.
- Latest direct request asks for current migration progress; source counts are inventory indicators, not a completion percentage.

## Research Findings
- At `035c7dd7b39cabeedac129fdadddaa36d0afc755`, `main` and `origin/main` match and the worktree is clean. The latest pushed migration is Batch 54 Pi `/logout`; Batch 53 added `/login`.
- Tracked source inventory: 740 Rust, 552 JS/TS, 220 PowerShell-family, 3 Python, 4 shell, and 1 CMD file; no tracked Swift/C# files. All JS/TS files remain under `scripts/kudu`; Python files remain under `scripts/cCleanerPlus`. Vendored/upstream and compatibility code are included in these counts, so they do not imply a first-party migration percentage.
- The Rust UI treats `/import` as a reserved-but-unsupported Pi builtin. Upstream Pi's pinned `668d7d7b570954715f7781bf22e005ad83d51b2e` import validates JSONL and recovery progress, preserves session identity/lineage, rejects duplicate IDs, publishes through `JsonlSessionRepo`, and switches the active session.
- Upstream `rpi-cli::session::import_session_file` is `pub(crate)`, not callable from `app-agent`; a simple copy would omit validation, locks, stable snapshot checks, and transactional publication.
- `app-agent` owns a long-lived `ChatSession` in its worker, while the Material UI's `switch_session(Resume(id))` stops the client and launches a fresh session. This gives import a complete runtime/resource/extension refresh path after the file is imported.
- `app-agent` already depends on `fs2` and the public harness JSONL repository APIs; importing need not mutate the current runtime. A native file picker can supply the import path, then a `SessionImported(id)` event can trigger the existing resume path.
- The Material chat poll loop owns the UI state transition, and the existing session selector uses the same `switch_session(Resume(id))` path as explicit session selection. Import can therefore finish atomically in app-agent, then request a normal restart without mutating the current session's live runtime.
- The pinned upstream importer uses a destination-local temporary directory, a stable history snapshot, recovery sidecar locking/validation, metadata-preserving `JsonlSessionRepo::create_typed`, duplicate rejection, and pair publication before opening the destination storage.
- `JsonlSessionRepo::create_typed` creates the canonical destination, and the pinned upstream importer publishes its staged JSONL and optional progress pair over that destination before reopening it. The implementation will preserve the same sequence across Windows/macOS/Linux using the standard filesystem rename semantics already relied on by the pinned runtime.
- Existing integration records identify upstream pi-rust revision `668d7d7b570954715f7781bf22e005ad83d51b2e`, version 0.24.0, MIT, with the upstream license and notice already retained under `LICENSES/third-party/`.
- The UI restart maps the imported ID to `args.session = Some(id)` on the normal `run_chat` startup path. Upstream duplicate detection uses an unscoped (`SessionScope::All`) metadata listing, so the adapted repository list must also use `cwd: None`.
- `JsonlSessionListOptions::default()` sets `cwd` to `None`, matching upstream's `SessionScope::All` duplicate check.
- The app has separate `can_manage_session` and session restart controls; import needs its own busy state and generic localized failure, while the worker can emit only the imported ID (not a local path) before the UI resumes it.
- `tempfile` is already in the workspace dependency set but is not yet a direct `app-agent` dependency. `fs2` is already directly available there for source recovery-pair locking.
- The import command uses the same `AgentChatPanel::poll` event loop as all other client events; defer `switch_session(Resume(id))` until after the loop so the current client borrow has ended.
- Import must use the stricter turn-idle gate (including OAuth and tool approval state) and reject while an extension dialog is open, because a successful import restarts the entire client.
- Independent review found that the common slash dispatcher can locally accept commands while image/text attachments are present; `/import` now rejects that case with localized guidance so a session switch does not silently discard queued attachments.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Do not implement file-copy-only `/import`. | Upstream behavior includes validation, recovery pairing, duplicate protection, transactional publication, and active runtime switching. |
| Port the pinned upstream `import_session_file` contract in app-agent, then resume through the existing UI session switch. | The upstream helper is private; the current app session switch correctly rebuilds all runtime and project-resource state from a session ID. |
| Allow `/import` with either a native file picker or a typed path. | This keeps command parity while providing a safe Material-native file selection route for paths with spaces. |
| Keep import failure text generic and do not echo the selected path. | Session paths can reveal local project names and user directory structure. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| First documentation patch did not match the generated table separator. | Re-read the initialized files and applied updates against their exact structure. |

## Resources
-
