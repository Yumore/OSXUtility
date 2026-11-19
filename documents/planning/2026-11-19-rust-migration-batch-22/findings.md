# Findings & Decisions

## Baseline
- Batch 21 is pushed at `610b67487171fe411f6719330634e15f366ed634`; `main` and `origin/main` matched and the worktree was clean at discovery.
- Batch 21 inventory: Rust 726, JS/TS 553, PowerShell-family 229, Python 3, shell 4, batch 1, Swift 0, C# 0. Counts are tracked file counts, not migration percentage.
- Batch 21 leaves pi-rust built-in/resource slash commands open. Cleaner Plus's manual config-directory selection and custom rule ordering are already present and must not be duplicated.

## Workstream Findings

### pi-rust slash commands
- The pinned source is `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Its TUI combines built-ins, registered extension commands, prompt-template resources, and generated `/skill:<name>` resources, with built-ins winning reserved-name collisions.
- The Material composer now suggests and dispatches `/clear` and visible `/new`, `/exit` and visible `/quit`, `/model`, `/context`, and `/session`; hidden `/q`, `/m`, and `/resume` aliases are accepted but not suggested. It also routes registered native extensions through the existing JSON callback, templates through `invoke_template`, and skills through `invoke_skill`.
- `/clear` starts a new saved session, `/exit` sends the standard egui window close request, `/context` opens the existing resources section, and `/session` opens the existing session selector. Exact `/model <id>` switches to a unique model; other queries open the existing selector without search prefill, which is the current Material UI limit.
- `/help` and `/?` show a localized incomplete-help notice. Other registered pi-rust built-ins without a verified equivalent Material action are reserved and show an unavailable notice; they cannot be shadowed by extensions/resources or accidentally sent to the model. Remaining commands include history, version/changelog, provider/thinking/tools/images, theme/compact/copy/hotkeys, skills/usage/session naming/settings/scoped-models, export/import/share/fork/clone/tree/trust/login/logout/reload. Full built-in help and these actions remain migration gaps.
- Suggestions cap at 50 and keep built-ins/extensions/templates ahead of skill entries when names collide. Exact unknown slash input remains an ordinary prompt; extension editor auto-send bypasses slash routing; resource/extension commands with staged attachments remain ordinary prompts as before.

### Cleaner Plus settings audit
- Python settings behavior for auto-save/protect/restore, manual config directory selection/reset and legacy migration, theme/language/tray/start-hidden, disk-profile refresh, update channel/checks, diagnostic export, and application auto-start is already reachable in Rust through the preferences, rule manager, cleanup, update, Activity, onboarding, or Startup UI. Manual config-directory controls and built-in/custom rule ordering were checked directly; no duplicate implementation was added.
- The only source-proven remaining Settings-page distinction is `sidebar_style` (icon left of text versus icon above text). Rust uses a fixed left-side, text-only navigation. A faithful port requires a broader navigation redesign and real per-page icons, so this batch leaves it open rather than introducing placeholder glyphs.

### Android CLI
- The Rust `android devices` empty-result path now gives the cable, USB authorization, and wireless-debugging recovery hints and points to `runtimes/android-cleanad/docs/01-准备工作.md`, matching the upstream Python command's recovery guidance. It does not change exit status, device selection, authorization, or JSON behavior. The app-cli/Windows path was not target-compiled on this macOS host.

### Root review
- Independent source review found that newly recognized slash dispatch could otherwise allow unimplemented pi-rust built-ins to fall through to `send_prompt` or be shadowed by a same-named extension/resource. The implementation now reserves the complete pinned built-in name/alias set and shows a localized unavailable notice for unmapped built-ins. Unknown, non-builtin slash text retains the upstream normal-prompt path.

## Verification
- Rust 2021 `rustfmt --check` passed on all four changed Rust files after formatting the one reported line; `git diff --check` passed.
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on the macOS host in 24.73 seconds. Existing `app-integration`/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain.
- No tests were run or added. No Windows/Linux target builds, desktop runtime, GUI, extension callback, or device validation were performed. The `app-cli` Android change is outside this host target check.
