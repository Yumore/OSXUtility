# Findings & Decisions

## Requirements
- The standing migration goal is full Rust migration while preserving the egui + Material UI, cross-platform behavior, and Simplified Chinese/Traditional Chinese/English support.
- Pinned pi-rust `/share` parity is in scope for this batch.
- Creating a remote gist transmits session content externally and must require a distinct, explicit UI confirmation.
- Do not call external sharing services or transmit any actual user session during this implementation.

## Research Findings
- The current branch is clean and matches `origin/main` at `c4f2963e09f006ea3cf58088a0d3d562ed184aaa` before this batch.
- Pinned source is pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`, v0.24.0, MIT; license and notice are retained in `LICENSES/third-party/`.
- GitHub CLI's official manual says `gh gist create` reads stdin when passed `-` and creates Secret Gists by default unless `--public` is set. GitHub Docs clarify Secret Gists are not private: anyone who gets the URL can view them. References: `https://cli.github.com/manual/gh_gist_create` and `https://docs.github.com/en/get-started/writing-on-github/editing-and-sharing-content-with-gists/creating-gists`.
- The local `gh` binary is not installed, so actual Gist creation and CLI stdout behavior are not runtime-verifiable on this host; no session content was sent.
- Independent review identified a disclosure mismatch: the canonical exporter appends recovery-copy messages, and its fallback serializes non-user/assistant message variants with `Debug`. The share-specific serializer now filters strictly to the persisted current chain and user/assistant entries, matching upstream output.
- Upstream registers `/share` in `crates/rpi-cli/src/interactive_tui/commands.rs` as `ShareCommand`, which sends `TuiMessage::ShareSession`.
- Corrected the previous audit: `/share` is implemented in the pinned upstream, under `crates/rpi-cli/src/interactive_tui/sessions.rs`; the earlier search looked in the wrong crate directory.
- Upstream `share_session` collects the current session's main-view entries chronologically, exports only user and assistant text into Markdown, then invokes `gh gist create --filename session.md -`; it falls back to clipboard when `gh` is missing or fails. The fallback reports clipboard-unavailable and points users to `/export`.
- The Material command parser reserves Pi built-ins, and `share` currently routes to the generic unsupported-built-in notice. Existing `/copy` copies only the latest assistant response; `/export` writes the full transcript to a chosen file. Neither supplies full transcript Markdown directly to the share flow.
- `app-agent::ChatClient::export` is currently path-based (`ChatExportFormat` plus destination path) and reports `ChatEvent::Exported { path }`; a clean full-transcript clipboard/gist route needs a new content seam or careful reuse of the canonical export path.
- Any GitHub gist option should be presented as a link-accessible external disclosure (the default upstream command does not pass `--public`), and must never be triggered by parsing `/share` alone.
- The previous migration status turn made no code changes. Existing Batch 45 Mac quarantine count is already implemented; do not duplicate it.
- `app-agent` exposes persisted session entries and the current tip through its long-lived worker. A dedicated `PrepareShare` command can build the upstream-compatible Markdown from the current parent chain without exporting recovery copies or internal entry variants.
- `app-integration::ProcessRunner` requires an absolute executable and does not support piped stdin. The upstream contract resolves `gh` through PATH and writes Markdown to stdin, so the unified agent feature needs a bounded, feature-local child process helper rather than weakening the generic process runner contract.
- The UI slash dispatcher separately classifies local commands allowed to be consumed when attachments are present. `/share` should report that unsent attachments are excluded instead of queuing the command as a model prompt.
- Material `/export` already displays a reminder to review sensitive conversation content before sharing; `/share` needs a specific disclosure before exposing the gist action.
- Adding `PrepareShare` plus a `ShareTranscript` event fits the existing app-agent command/event boundary without changing the current runtime session.
- During an active model run, the worker explicitly defers export/import requests until the run settles. The Material `/share` handler must gate the request through `can_manage_turn()` and pending OAuth/approval/extension interactions.
- `extension_command_autocomplete.rs` owns built-in suggestions and `help.rs` owns the built-in command list; both need `/share` entries in addition to parser dispatch and reserved-name protection.
- `AgentChatPanel` is `Default`-constructed. The share flow is held in a dedicated child-module state object and should be reset when the chat client/session is stopped, because pending preparation events from an old client are discarded.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a Material consent step before the upstream GitHub gist behavior. | `/share` sends session content to a network service; a slash command alone is not informed consent for this disclosure. |
| Preserve clipboard export as a local path. | Upstream uses clipboard when `gh` is unavailable or gist creation fails; the unified app should retain an explicit local fallback. |
| Serialize only the persisted current entry chain using upstream `/share` formatting. | This excludes recovery-copy and internal entry variants while matching upstream's user/assistant text, thinking, tool-call, and image-placeholder rules. |
| Use a feature-local `gh` child process with fixed arguments, bounded output, Windows hidden console, and a timeout. | `ProcessRunner` intentionally has no stdin contract and `gh gist create` must receive the transcript on stdin. |
| Block `/share` while a turn is active and refuse pending composer attachments. | This prevents incomplete transcript capture and makes the material covered by consent explicit. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| First planning update patch did not match current table lines. | Re-read the files and split the update into smaller patches. |
| Follow-up plan update applied findings content to the wrong file context. | Re-read each target and patch the plan and findings files separately. |
| Initial Cargo check command passed the Gradle-only `--no-parallel` flag. | Removed that flag and started the supported locked, offline host check with `--jobs 6`. |
| A combined documentation patch targeted an inventory line in the wrong file. | Re-read each document tail and applied the demand, logger, and planning additions to their correct files. |

## Resources
- Pinned pi-rust source: `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/commands.rs` and `sessions.rs`.
