# Android Feature Guide

AntiDefender's Android pages require ADB on Windows and require you to approve USB debugging on the phone. If multiple devices are connected, select the target manually; the app never chooses the first device automatically.

## Current support

- The page can inspect ADB, Android USB devices, component state from the fixed cleanup policy, and notification-channel candidates. Read-only checks do not modify the phone.
- Preview, backup, confirmation, suspend/restore, and post-write verification are available only for fixed components allowed by policy. This is not a full app uninstaller or a phone malware scanner.
- The Vivo/iQOO Quick App service has a restricted backup, confirmation, and verification workflow. Disabling it may stop the fixed service process `com.vivo.hybrid`.
- Notification channels support scanning, filtering, read-only previews, and batch disable/restore. Each batch first creates a same-device state backup covering all targets, then asks you to verify each item in Android Settings and rereads the state after writing. Processing stops on any failure or unknown state.
- `android channels verify` read-only verifies channels explicitly named on the command line. It does not output notification contents or other channels and does not modify the device. Unverifiable state is reported as unknown.
- `android channels export` writes the full candidate list from the current scan to a new JSON file by default. Use `--format tsv` to export a restricted subset for `verify/enable/disable --file`. JSON is limited to 4 MiB and TSV to 1 MiB; both require an absolute path and an existing ordinary parent directory, and refuse to overwrite. TSV contains only package name, channel ID, and channel name. Items exceeding the Rust write-entry ID character or length limits are omitted and counted. Neither format contains device serials, notification contents, or raw system responses.
- `android quickapp check` (alias `list`) reports install, suspended, and running state for entries in the fixed policy list. Unknown state is shown as unknown. It does not read usage statistics or output the full app package list or raw package names.
- The 38 built-in model/version records are used only for matching and diagnostics. **0 of 38 recipes are currently safe to execute.** The app does not run upstream Python or click Settings pages automatically.
- `android check` and status JSON v5 read lock state only from explicit Boolean fields in the system window policy. Missing, conflicting, or malformed output is reported as unconfirmed. The summary includes `stayOnWhilePluggedIn` (accepts only numeric values 0–7), `developerOptionsEnabled` (accepts only explicit 0/1), `foldOpenLikely` (a screen aspect-ratio heuristic above 0.8, not a hinge-sensor reading), and `backupAvailability` (`available_for_device`, `no_indexed_backups`, or `unknown`). The backup field checks only the device identity digest of the newest valid record for the current model; JSON contains no backup ID, path, manifest, or serial. Unconfirmed fields are `null` or `unknown` and listed in `unavailableSections` (the fold estimate is cleared together with `screen`). Input interception remains unconfirmed: the upstream probe injects `KEYCODE_UNKNOWN`, while Rust read-only diagnostics send no key events. JSON consumers must recognize `schemaVersion: 5`.
- `finish` can restore the plugged-in stay-awake value when a backup for the same device exists, then send a HOME key event. Sending the event does not prove that the phone returned to its home screen.
- `dev-off` disables wireless debugging, Developer options, and USB debugging in that order, with USB debugging turned off last. If the connection drops before state can be reread, the result is unknown; check the phone.
- `finish` and `dev-off` are wired into GUI/CLI flows but have not been verified on a real device. Confirm the result on the phone.
- The help page includes a local step-by-step guide for first connection, Developer options, and USB debugging. The feedback entry opens an AndroidAdCleaner GitHub issue template only after you click it.
- The app does not fill out forms, generate or copy feedback drafts, attach device information or logs, or upload remote diagnostic logs.

## ADB and USB drivers

- Prefer an ADB installation already on this computer. If installation is required, install only the fixed Google Platform-Tools version from configuration after its SHA-256 check passes.
- Automatic Google/Samsung driver installation is restricted by a signed-publisher allowlist, hardware-ID match, administrator privileges, and explicit confirmation. For other vendors, the app provides only official driver sources and will not automatically install a driver from an unknown signer.
- CLI `android usb scan` read-only summarizes Android USB interfaces, ADB interfaces, and abnormal/unknown states detected by Windows PnP. It does not output device identifiers, device names, or raw PnP data, and does not select a device or install a driver.
- Confirm the target phone before installing a driver. PnPUtil may update other compatible devices. After cancelling or disconnecting, check device status again; do not assume installation completed successfully.
- If a Huawei or Honor device has no ADB interface, confirm USB debugging is enabled and authorized, and check Developer options for “Allow ADB debugging in charge-only mode.” Install a driver with the corresponding phone utility, exit that utility, then reconnect. Native HarmonyOS NEXT 5.0 and later is outside Android ADB support; this app does not call HDC.

## CLI inspection and backup commands

```powershell
.\antidefender-cli.exe android devices
.\antidefender-cli.exe android usb scan
.\antidefender-cli.exe android check --serial <SERIAL>
.\antidefender-cli.exe android ui-check --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL> --show-content
.\antidefender-cli.exe android ui-scan --serial <SERIAL>
.\antidefender-cli.exe android ui-scan --serial <SERIAL> --max-pages 20 --show-content
.\antidefender-cli.exe android channels --serial <SERIAL>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.json>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.tsv> --format tsv
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID>
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID> --apply
.\antidefender-cli.exe android channels verify --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android quickapp check --serial <SERIAL>
.\antidefender-cli.exe android quickapp --serial <SERIAL>
.\antidefender-cli.exe android status-json --serial <SERIAL>
.\antidefender-cli.exe android window-observe --serial <SERIAL>
.\antidefender-cli.exe android upstream-version-check
.\antidefender-cli.exe android explore --serial <SERIAL> --output <REPORT.json>
.\antidefender-cli.exe android adapt gen --report <REPORT.json> --selections <SELECTIONS.json>
.\antidefender-cli.exe android adapt draft list
.\antidefender-cli.exe android adapt check --id <DRAFT_ID>
.\antidefender-cli.exe android adapt draft show --id <DRAFT_ID>
.\antidefender-cli.exe android backup list
.\antidefender-cli.exe android backup inspect --id <BACKUP_ID> [--serial <SERIAL>]
.\antidefender-cli.exe android backup create --serial <SERIAL> --confirm
.\antidefender-cli.exe android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>
.\antidefender-cli.exe android backup delete --id <BACKUP_ID> --confirm
.\antidefender-cli.exe android backup restore components --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore quickapp --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]
```

`<SERIAL>` is a local placeholder. Do not copy a real device serial into a public issue, chat, or screenshot. `ui-check` prints only screen dimensions and node counts; it does not click or change settings.

`ui-list` shows aggregate information only by default. With the explicit `--show-content` option, it temporarily displays visible text and standard switch states from the current page in the terminal. This content is not written to operation logs, reports, or backups and contains no device serial, resource ID, or raw XML. Text without a package owner and `com.android.systemui` are hidden by default; adding `--include-systemui` may reveal notifications or other personal information. Custom-drawn switch state is not guessed; unknown `checked` state remains unknown. The command does not click, scroll, provide coordinates, or generate a change plan.

`ui-scan` reads standard switches one screen at a time from a recognized vertical list in the foreground app, up to 60 screens by default. Use `--max-pages 1..60` to lower the limit. It scrolls the current page but does not click switches or write settings. It stops if the window owner changes, the scroll area is unclear, the page changes, or a slider/adjustable control appears. The page remains at the scan position afterward. Switch labels and states are hidden unless `--show-content` is explicitly provided; output is limited to 128 items and 32 KiB and is not written to local logs, reports, or backups. Unknown switch state remains unknown; radio buttons and controls whose labels cannot be uniquely associated are omitted.

`window-observe` hides window package/component names by default. Even with `--show-owner`, it provides only a read-only ownership hint; it does not prove page identity or authorize clicking or changing the device. `upstream-version-check` contacts the fixed AndroidAdCleaner upstream version endpoint and compares it with the local migration baseline. It does not check for AntiDefender updates, download, or install anything, and sends no device fields. The remote endpoint can still see the request's source IP.

`explore --output` saves a bounded, single-screen exploration summary to a new file. After you inspect it and manually prepare a selections JSON file, `adapt gen` (equivalent to `adapt draft save`) validates the input and saves a Rust device-model draft in the current user's directory. Drafts are never executable; the app does not generate or run Python and does not connect to or write to the phone. `adapt draft list/show` lists or views local drafts. `adapt check` (also written `adapt draft check`) validates a saved draft and its exploration report offline. It does not connect to a phone and cannot prove a recipe works on a real device. The upstream interactive `adapt check` and recipe executor are not exposed; do not treat offline validation as device compatibility confirmation.

`channels export` writes candidate JSON (`schemaVersion: 1`) by default, including full candidate package names, channel IDs, channel names, and counts. `--format tsv` writes three columns—package name, channel ID, and channel name—for `channels verify|enable|disable --file`. TSV omits IDs longer than 256 bytes or outside the ASCII letters, digits, and `_-.:` character set, and reports the omitted count; use the default JSON for the full candidate list. JSON is limited to 4 MiB and TSV to 1 MiB. Both require an absolute output path and an existing ordinary parent directory, and refuse to overwrite an existing file. Package and channel identifiers may reveal apps installed on the phone; inspect exports before sharing. Exports contain only the current scan and no serial, notification contents, raw system response, or device-write action.

`channels disable` accepts repeated `--channel PACKAGE:CHANNEL_ID` options, up to 512 items per batch. It rescans and previews all targets first. Without `--apply`, it never modifies the phone. After adding `--apply`, you must still enter the exact confirmation phrase shown by the program in an interactive terminal; non-interactive terminals refuse to run it. Before execution, the app creates a local backup covering all target channels, then opens recognized Android notification settings pages one item at a time. For each item it verifies the app owner, target channel title, and unique switch, then rereads the state after the change. Any failure, unknown page, or uncertain result stops the remaining items. The app reports completed items and the backup ID; it never claims the whole batch succeeded when only part did.

`channels restore` requires an explicit backup ID from the same device. The app uses the backup to determine targets, so it can preview a disabled channel even if that channel is no longer in the current candidate list; it never guesses a target from the channel name. If any backup channel cannot be safely identified on the current device, preview fails closed. Without `--apply`, it only previews. With `--apply` and the exact confirmation phrase in an interactive terminal, it first creates a backup of current state covering all targets, then restores the recorded enabled/disabled state through supported settings pages and rereads it. Original importance levels are not restored. Unknown pages, state changes, unknown app notification permission, or possible side effects stop the remaining work and preserve the backup. The app does not send HOME.

For disable and restore, the app refuses the operation or attempts to undo the current target and stop the batch if it cannot recognize the page, cannot safely preserve the app's notification permission, or detects a possible app-wide switch/other-channel side effect. On success, it reports the pre-operation backup ID. Partial completion reports the processed count, backup ID, and reason for stopping. GUI and CLI both use per-item transactions; a batch is not atomic. Unrecognized OEM pages are never handled by guessing coordinates or choosing the first switch.

`quickapp check` / `quickapp list` inspect only entries in the fixed Quick App policy. If package enumeration fails, the command exits with an error instead of reporting unknown entries as uninstalled. Incomplete suspended/running state is shown as unknown. It does not read `dumpsys usagestats`, raw package names, or device serials.

Review the page preview before every device change, then provide the explicit confirmation. Most existing CLI device-write commands use `--confirm`; `channels disable|restore` and `backup restore` require explicit `--apply` and then the full confirmation phrase shown for that flow in an interactive terminal. Without `--apply`, they only preview; these two device-write flows refuse non-interactive terminals. `backup export` is an explicitly requested local file export. `backup delete` only previews without `--confirm`; after `--confirm`, it still requires an exact interactive confirmation. A disconnect is not proof that a change succeeded.

`android backup create --serial <SERIAL> --confirm` first lists suspended-state values that can safely be recorded for fixed components. It writes to the local backup directory only after you enter the exact confirmation phrase shown by the program. It scans again before confirmation and refuses to create the backup if state changed. A snapshot contains only verified suspension state for fixed components and the plugged-in stay-awake value when readable (accepts only 0–7). It does not save app data, notification channels, or notification contents, and does not change phone settings. This command requires an interactive terminal.

`android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>` exports only a verified backup manifest from the valid index as JSON. The export includes device model, system version, app/component identifiers and state, backup settings values, and a device identity digest; it contains no plaintext serial. The destination must be an absolute path, and an existing file is not overwritten. Store exports carefully and do not share them publicly.

`android backup delete --id <BACKUP_ID> --confirm` deletes only a local backup present in the valid index; it does not connect to or modify the phone. You must enter the full confirmation phrase in an interactive terminal; non-interactive execution is refused. Deletion requires the backup directory to contain only a regular `manifest.json`; extra files or reparse points cause refusal, and the app never recursively deletes the directory. It rereads the index after deletion to verify the result.

`android quickapp --serial <SERIAL>` is shorthand for `android quickapp check --serial <SERIAL>` and preserves the upstream read-only behavior when no action is specified. It still uses the fixed list and does not read usage statistics or output the full app list.

`android backup restore components` handles only fixed-component suspension records in the backup and uses the component restore preview; other backup records are listed with skip reasons. `android backup restore quickapp` restores only an exact-match Vivo/iQOO Quick App service setting; when the preview turns the service off, it also explains whether the fixed service process may need to stop. Both modes require explicit `--serial` and `--backup`, and verify that the backup belongs to that device. After `--apply`, interactive confirmation is still required; the existing flow backs up current state before changes and verifies afterward. Cancellation or disconnection can leave a partial result; check the command report, device state, and new backup.

This is not a general-purpose backup restore tool. Only explicitly implemented restore types are supported. Use `android channels restore` with a same-device backup containing supported channel state to restore notification channels. Restore plugged-in stay-awake separately with `android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]`. That entry changes only this setting, saves and rereads the current value before/after, and does not send HOME. `android finalize finish` is a separate shutdown flow that restores plugged-in stay-awake and sends a HOME key event. Do not use a restore mode for a backup type it does not support.

## Privacy and limitations

The app does not read notification contents or automatically send device-page content over the network. The feedback entry is a GitHub issue-template link without query parameters; opening it does not fill in, copy, or submit content. The app does not generate feedback drafts or upload remote diagnostic logs. Exploration reports do not store page text, control IDs, or raw hierarchy, but may contain the model and system version; inspect them before sharing. Backups are stored in the current Windows user's directory. Real Android devices, OEM page differences, and USB driver installation still require device-by-device verification.
