# Findings & Decisions

## Requirements
- Add a standalone Rust Machunt CLI entry that reuses the native scanner and report exporters.
- Cover `--deep`, optional `--json`/`--html`, and always-generated timestamped text output.
- Only explicit CLI mode may write files; normal app startup must continue directly to GUI.
- Allow current working directory or explicit user-selected output directory; preserve optional/default Desktop mirror behavior and `--no-desktop` control.
- Keep the Material exporter Rust schema v1 unchanged and adapt standalone CLI JSON to the legacy Bash v2 field shape; keep MIT license notice and source files.
- Do not run tests, commit, push, or touch Android/Pi. Run targeted rustfmt, diff check, and locked offline Cargo check for affected Rust crate.

## Research Findings
- Bash `machunt.sh` is v2.0.0. Default run always writes `machunt_report_<YYYYMMDD_HHMMSS>.txt` in current working directory. `--html` adds `machunt_report_<timestamp>.html`; `--json` adds `machunt_summary_<timestamp>.json`. Both optional files can be requested together with text. Unless `--no-desktop` is present, each artifact is copied to `$HOME/Desktop`.
- Bash `--deep` enables section 24 unified-log triage; `--help` and `--version` are standalone command behavior. The requested CLI subset is `--deep`, `--json`, `--html`, text default; add `--output-dir` and `--no-desktop` for safe user-directed output.
- `app-unified::main` has existing explicit internal CLI branches before GUI startup and then calls `run_application()`. New Machunt dispatch must be exact-match opt-in before that fall-through.
- Native scanner is `machunt_audit::scan_with_options(include_deep_unified_log)`. Existing format functions are `machunt_audit::export::{text,json,html}` and Material already uses them; no duplicate scanner or renderer is needed.
- Existing app JSON exporter emits `schema_version: 1` with `platform`, `read_only`, finding counts/status/notes and finding objects `{severity,category,title,detail,path}`. Bash v2 JSON emits `{tool,host,scanned_at,privileged,report_file,score,grade,counts,findings}` with finding `{severity,module,message}`. The standalone CLI has a separate adapter preserving the Bash v2 key and finding shape; the Material exporter stays untouched.
- CLI mapping: Rust `critical`/`warning`/`info` become Bash `crit`/`med`/`low`; current Rust scanner has no `high` severity, so `high` count is zero. Rust `category` maps to `module`, and `title` plus `detail` map to `message`. The `report_file` points to the generated text report. `score`/`grade` use Rust scoring semantics rather than Bash v2's severity-weight formula. The old schema has no field for Rust finding paths or scan completeness.
- If `Report.truncated` is true, `other_findings` is nonzero, or requested deep-log results are incomplete, the CLI omits JSON and returns an explicit error after saving available text/HTML output. This avoids presenting incomplete counts as complete legacy JSON. Text remains available; HTML also remains if requested.
- Safe output plan: create files exclusively (fail if name already exists), do not create an arbitrary missing output directory, and use the Desktop mirror only after successful primary outputs. Report mirror failures to stderr without deleting or replacing destination files.
- `OSXUtility/Resources/Machunt-LICENSE.txt` is the MIT notice; current macOS packager already copies it to `Contents/Resources/Licenses/Machunt-LICENSE.txt`. Keep this copy and `machunt.sh` unchanged.
- The app binary is `osxutility-unified`; existing no-argument path remains GUI. Only CLI mode will scan/write output.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use `--machunt-report` as explicit mode, followed by supported options | This keeps app launch unchanged and avoids treating ordinary app flags as a scan request. |
| Keep the app's Rust JSON schema v1 and add a CLI-only Bash v2 adapter | Standalone CLI compatibility is tied to the established Bash keys; Material consumers remain on their current versioned schema. |
| Refuse Bash v2 JSON when counts cannot be complete | Rust records truncation/hidden findings without severity breakdowns, so accurate legacy counts cannot be reconstructed. |
| Use exclusive create for timestamped files and mirrors | Prevents collisions from overwriting existing user reports. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Independent review found that the Rust `--version` output omits the upstream `machunt v2.0.0` version, and `--help` likewise omits it. The Bash source declares `MACHUNT_VERSION="2.0.0"` and prints it for both commands. | Follow-up required: preserve the upstream CLI version text. |
| The Rust CLI currently exposes only a selected subset of the Bash options. The source declares additional modes including `--redact`, `--app-integration`, and native audit switches; the migration objective requires an option-by-option parity audit before treating the standalone CLI as migrated. | Follow-up required: compare all upstream options against Rust scanner capabilities and implement or explicitly route each supported mode; keep the legacy source until parity is demonstrated. |

## Parent Review: Upstream Option Parity
- The upstream declares `MACHUNT_VERSION="2.0.0"`; `-v`/`--version` prints `machunt v2.0.0`, and help uses the same versioned product heading. Rust currently prints a generic compatibility string for version and no version in help.
- Output/privacy flags: `--json`, `--html`, `--deep`, `--redact`, `--no-desktop`.
- Integration flags: `--app-integration` and 18 `--native-*` switches (system posture, launch persistence, background items, misc persistence, profiles, kernel extensions, running processes, hosts mappings, SUID files, shell startup, known IOCs, TCC, accounts, SSH keys, network neighborhood, security updates, environment persistence, trusted certificates).
- Rust currently implements only `--json`, `--html`, `--deep`, `--no-desktop`, its added `--output-dir`, help and version, and rejects the remaining upstream switches. `--redact` has a privacy-sensitive output contract; integration flags change which sections the script delegates to its host. Their Rust semantics must be reviewed before marking CLI parity complete.
- The Rust `baseline::scan()` currently invokes `/usr/bin/osascript` to read login items and writes `$HOME/.machunt_baseline.txt` when no baseline exists. Upstream `--app-integration` explicitly disables both Apple Events and persistent baseline writes. An integration-mode adapter must not call this default baseline collector unchanged.
- Parent independently ran locked/offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`; it passed with existing dead-code and dependency future-compatibility warnings. No tests or CLI runtime scan were run.

## Follow-up: v2.0.0 CLI option mapping
- Exact identity output is `machunt v2.0.0`; help uses the same heading. `--redact` affects the text header's host/user, HTML header's host, JSON `host`, and any matching machine/user identity embedded in finding strings or `report_file`. Preserve the Bash v2 JSON top-level keys; do not add a username key.
- `--app-integration` forces `no_desktop`, skips the Rust baseline collector entirely (which also avoids its `osascript` Apple Events query), and preserves explicit output directory behavior.
- Native switches map to Rust collectors: `system-posture`→`system_posture`; `launch-persistence`→`persistence`; `background-items`→`background_items`; `persistence-misc`→`persistence_misc`; `configuration-profiles`→`configuration_profiles`; `kernel-extensions`→`kernel_extensions`; `running-processes`→`running_processes`; `hosts-mappings`→`hosts_mappings`; `suid-files`→`suid_files`; `shell-startup`→`shell_startup`; `known-iocs`→`known_iocs`; `tcc-access`→`tcc_access`; `accounts`→`accounts`; `ssh-keys`→`ssh_keys`; `network-neighborhood`→`network_neighborhood`; `security-updates`→`security_updates`; `environment-persistence`→`environment_persistence`; `trusted-certificates`→`trusted_certificates`. Honor these skips only with app integration; without that mode the upstream switches are accepted but do not suppress checks.
- App-integration mode suppresses standalone-only Rust collectors, including `network_settings` (DNS/proxy), `network_connections` (listening/established sockets), `browser_extensions`, `recent_configuration_files`, and `quarantined_downloads`; baseline is separately disabled. `--native-hosts-mappings` controls only `hosts_mappings`, independently from `network_settings`.
- `Report` and findings are cloned for CLI redaction before invoking the existing text/HTML exporters; Material continues using the unchanged exporter path. The CLI adapter redacts its Bash-compatible `host` and `report_file` fields and finding messages while preserving schema keys and severity/module/message field shape.
- Actual scanner output may contain host/user strings in notes, finding text, or paths. Redaction must cover those report fields as well as explicit metadata; replacement tokens come from the system's ComputerName/HostName/LocalHostName/hostname, `whoami`, and the current home path. If identity collection fails in redaction mode, fail before writing reports rather than claim the result is redacted.
- No additional third-party behavior is introduced. The upstream shell and MIT notice remain unchanged.

## Follow-up limitations
- The legacy Bash v2 JSON contract has no field for scanner notes or omitted checks. The CLI keeps that shape unchanged and points users to the always-generated text report in `--help`; text and HTML include the integration-mode skip notes. A consumer that reads only JSON cannot discover the skipped-check list from that JSON document alone.
- With `--redact`, CLI error diagnostics are sanitized using the collected host/user/home tokens; if identity collection itself fails, the CLI hides diagnostic details. This includes argument errors and Desktop-copy diagnostics.
- The requested follow-up explicitly prohibited builds and tests. Prior Batch 98 macOS Cargo checks predate this option-parity change and do not validate this final diff; Linux compilation and runtime behavior are also unverified.

## Resources
- `OSXUtility/Resources/machunt.sh`
- `OSXUtility/Resources/Machunt-LICENSE.txt`
- `runtimes/app-unified/src/main.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/export.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
