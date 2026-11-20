use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

const LOGIN_LABEL: &str = "com.yumore.osxutility.unified.login";
const LOGIN_PLIST: &str = "com.yumore.osxutility.unified.login.plist";
const MAX_ITEMS: usize = 20_000;
const MAX_PLIST_BYTES: u64 = 1_000_000;
const MAX_SCAN_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_AUDIT_ITEMS: usize = 500;
#[cfg(target_os = "macos")]
const MAX_AUDIT_BYTES: u64 = 16 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_AUDIT_SCAN_TIME: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
const PLIST_COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "macos")]
const MAX_PLIST_JSON_BYTES: usize = 8_000_000;

#[cfg(target_os = "macos")]
struct ScanOptions {
    max_items: usize,
    max_bytes: u64,
    time_limit: Option<Duration>,
    include_app_login: bool,
    include_system_directories: bool,
    include_disabled_items: bool,
    exclude_managed_login: bool,
    include_hidden_items: bool,
    follow_plist_symlinks: bool,
    report_skipped_launch_items: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MacStartupKind {
    UserAgent,
    SystemAgent,
    SystemDaemon,
    AppLogin,
}

impl MacStartupKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserAgent => "User LaunchAgent",
            Self::SystemAgent => "System LaunchAgent",
            Self::SystemDaemon => "System LaunchDaemon",
            Self::AppLogin => "OSXUtility login item",
        }
    }

    fn is_system(self) -> bool {
        matches!(self, Self::SystemAgent | Self::SystemDaemon)
    }
}

#[derive(Clone)]
pub struct MacStartupItem {
    pub label: String,
    pub command: String,
    pub program_arguments: Vec<String>,
    pub executable: Option<String>,
    pub audit_program: Option<String>,
    pub run_at_load: bool,
    pub keep_alive: bool,
    pub parse_failed: bool,
    pub location: String,
    pub kind: MacStartupKind,
    pub enabled: bool,
    pub stale: bool,
    pub conflict: bool,
    pub can_enable: bool,
    active_path: PathBuf,
    disabled_path: PathBuf,
    observed_path: Option<PathBuf>,
    fingerprint: Option<[u8; 32]>,
}

#[derive(Clone, Default)]
pub struct MacStartupReport {
    pub items: Vec<MacStartupItem>,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

#[cfg(target_os = "macos")]
pub fn scan() -> Result<MacStartupReport, String> {
    scan_with_options(ScanOptions {
        max_items: MAX_ITEMS,
        max_bytes: MAX_SCAN_BYTES,
        time_limit: None,
        include_app_login: true,
        include_system_directories: false,
        include_disabled_items: true,
        exclude_managed_login: true,
        include_hidden_items: true,
        follow_plist_symlinks: false,
        report_skipped_launch_items: false,
    })
}

#[cfg(target_os = "macos")]
pub fn scan_for_security_audit() -> Result<MacStartupReport, String> {
    scan_with_options(ScanOptions {
        max_items: MAX_AUDIT_ITEMS,
        max_bytes: MAX_AUDIT_BYTES,
        time_limit: Some(MAX_AUDIT_SCAN_TIME),
        include_app_login: false,
        include_system_directories: false,
        include_disabled_items: true,
        exclude_managed_login: true,
        include_hidden_items: true,
        follow_plist_symlinks: false,
        report_skipped_launch_items: false,
    })
}

#[cfg(target_os = "macos")]
pub fn scan_for_machunt() -> Result<MacStartupReport, String> {
    scan_with_options(ScanOptions {
        max_items: MAX_AUDIT_ITEMS,
        max_bytes: MAX_AUDIT_BYTES,
        time_limit: Some(MAX_AUDIT_SCAN_TIME),
        include_app_login: false,
        include_system_directories: true,
        include_disabled_items: false,
        exclude_managed_login: false,
        include_hidden_items: false,
        follow_plist_symlinks: true,
        report_skipped_launch_items: true,
    })
}

#[cfg(target_os = "macos")]
fn scan_with_options(options: ScanOptions) -> Result<MacStartupReport, String> {
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let mut directories = if options.include_system_directories {
        vec![
            (
                PathBuf::from("/Library/LaunchAgents"),
                MacStartupKind::SystemAgent,
            ),
            (
                PathBuf::from("/Library/LaunchDaemons"),
                MacStartupKind::SystemDaemon,
            ),
            (home.join("Library/LaunchAgents"), MacStartupKind::UserAgent),
        ]
    } else {
        vec![
            (home.join("Library/LaunchAgents"), MacStartupKind::UserAgent),
            (
                PathBuf::from("/Library/LaunchAgents"),
                MacStartupKind::SystemAgent,
            ),
            (
                PathBuf::from("/Library/LaunchDaemons"),
                MacStartupKind::SystemDaemon,
            ),
        ]
    };
    if options.include_system_directories && unsafe { libc::geteuid() } == 0 {
        directories.extend([
            (
                PathBuf::from("/System/Library/LaunchAgents"),
                MacStartupKind::SystemAgent,
            ),
            (
                PathBuf::from("/System/Library/LaunchDaemons"),
                MacStartupKind::SystemDaemon,
            ),
        ]);
    }
    let mut report = MacStartupReport::default();
    let mut total_bytes = 0_u64;
    let mut candidate_files = 0_usize;
    let started = Instant::now();

    'directories: for (directory, kind) in directories {
        if options
            .time_limit
            .is_some_and(|limit| started.elapsed() >= limit)
        {
            report.truncated = true;
            report
                .warnings
                .push("Launch item scan reached its time limit.".to_owned());
            break;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                report.truncated = true;
                report
                    .warnings
                    .push(format!("Could not read {}: {error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            if options
                .time_limit
                .is_some_and(|limit| started.elapsed() >= limit)
            {
                report.truncated = true;
                report
                    .warnings
                    .push("Launch item scan reached its time limit.".to_owned());
                break 'directories;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    report.truncated = true;
                    report
                        .warnings
                        .push(format!("Could not read a launch item: {error}"));
                    continue;
                }
            };
            let path = entry.path();
            let file_name = path.file_name();
            let plist_candidate = path
                .extension()
                .is_some_and(|extension| extension == OsStr::new("plist"));
            let Some(filename) = file_name.and_then(|name| name.to_str()) else {
                if plist_candidate {
                    report_skipped_launch_item(
                        &options,
                        &mut report,
                        "A launch-item path could not be represented safely; it was skipped.",
                    );
                }
                continue;
            };
            let plist_candidate = plist_candidate || filename.ends_with(".plist");
            let Some(path_string) = path.to_str() else {
                if plist_candidate {
                    report_skipped_launch_item(
                        &options,
                        &mut report,
                        "A launch-item path could not be represented safely; it was skipped.",
                    );
                }
                continue;
            };
            if path_string.chars().any(char::is_control) {
                if plist_candidate {
                    report_skipped_launch_item(
                        &options,
                        &mut report,
                        "A launch-item path could not be represented safely; it was skipped.",
                    );
                }
                continue;
            }
            if !options.include_hidden_items && filename.starts_with('.') {
                continue;
            }
            if options.exclude_managed_login
                && (filename == LOGIN_PLIST
                    || filename.strip_suffix(".disabled") == Some(LOGIN_PLIST))
            {
                continue;
            }
            let disabled = filename.ends_with(".plist.disabled");
            if disabled && !options.include_disabled_items {
                continue;
            }
            if !disabled && !filename.ends_with(".plist") {
                continue;
            }
            if candidate_files >= options.max_items {
                report.truncated = true;
                break 'directories;
            }
            candidate_files += 1;
            if filename.chars().any(char::is_control) {
                report_skipped_launch_item(
                    &options,
                    &mut report,
                    "A launch-item path could not be represented safely; it was skipped.",
                );
                continue;
            }
            if !is_regular_file_for_scan(&path, options.follow_plist_symlinks) {
                report_skipped_launch_item(
                    &options,
                    &mut report,
                    "A candidate launch item could not be inspected safely; it was skipped.",
                );
                continue;
            }
            let bytes = match read_startup_file_for_scan(&path, options.follow_plist_symlinks) {
                Ok(bytes) => bytes,
                Err(error) => {
                    report.truncated = true;
                    report.warnings.push(error);
                    continue;
                }
            };
            total_bytes = total_bytes.saturating_add(bytes.len() as u64);
            if total_bytes > options.max_bytes {
                report.truncated = true;
                report
                    .warnings
                    .push("Launch item scan reached its total file-size limit.".to_owned());
                break 'directories;
            }
            let parsed_info = plist_dictionary(&bytes);
            if parsed_info.is_none() {
                report.warnings.push(format!(
                    "Could not parse launch item plist, or plutil timed out: {}",
                    path.display()
                ));
            }
            let parse_failed = parsed_info.is_none();
            let info = parsed_info.unwrap_or_default();
            let audit_program = plist_audit_program(&info);
            let (active_path, disabled_path) = if disabled {
                let active_name = filename.trim_end_matches(".disabled");
                (path.with_file_name(active_name), path.clone())
            } else {
                (
                    path.clone(),
                    path.with_file_name(format!("{filename}.disabled")),
                )
            };
            let label = info
                .get("Label")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    active_path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or(filename)
                        .to_owned()
                });
            let command_parts = plist_command(&info);
            let command = command_parts.join(" ");
            let run_at_load = info.get("RunAtLoad").is_some_and(plist_value_is_truthy);
            let keep_alive = info.get("KeepAlive").is_some_and(plist_value_is_truthy);
            let executable = command_parts
                .first()
                .map(|program| mac_executable_candidate(program));
            let stale = parse_failed
                || command_parts
                    .first()
                    .is_none_or(|program| !mac_executable_exists(program));
            let conflict = path_exists_without_links(if disabled {
                &active_path
            } else {
                &disabled_path
            })
            .unwrap_or(true);
            report.items.push(MacStartupItem {
                label,
                command,
                program_arguments: command_parts,
                executable,
                audit_program,
                run_at_load,
                keep_alive,
                parse_failed,
                location: path.display().to_string(),
                kind,
                enabled: !disabled,
                stale,
                active_path,
                disabled_path,
                observed_path: Some(path.clone()),
                fingerprint: Some(fingerprint(&bytes)),
                conflict,
                can_enable: true,
            });
        }
    }

    if options.include_app_login {
        append_app_login_item(&home, &mut report);
    }
    report
        .items
        .sort_by(|left, right| left.label.to_lowercase().cmp(&right.label.to_lowercase()));
    Ok(report)
}

#[cfg(target_os = "macos")]
fn report_skipped_launch_item(options: &ScanOptions, report: &mut MacStartupReport, warning: &str) {
    if !options.report_skipped_launch_items {
        return;
    }
    if !report.warnings.iter().any(|existing| existing == warning) {
        report.warnings.push(warning.to_owned());
    }
}

#[cfg(target_os = "macos")]
fn append_app_login_item(home: &Path, report: &mut MacStartupReport) {
    let active_path = home.join("Library/LaunchAgents").join(LOGIN_PLIST);
    let disabled_path = active_path.with_file_name(format!("{LOGIN_PLIST}.disabled"));
    let active = read_if_regular(&active_path);
    let disabled = read_if_regular(&disabled_path);
    let conflict = (active.is_some() && disabled.is_some())
        || path_exists_without_links(&active_path).unwrap_or(false) && active.is_none()
        || path_exists_without_links(&disabled_path).unwrap_or(false) && disabled.is_none();
    let (observed_path, bytes, enabled) = if let Some(bytes) = active {
        (Some(active_path.clone()), Some(bytes), true)
    } else if let Some(bytes) = disabled {
        (Some(disabled_path.clone()), Some(bytes), false)
    } else {
        (None, None, false)
    };
    let info = bytes.as_deref().and_then(plist_dictionary);
    if bytes.is_some() && info.is_none() {
        report
            .warnings
            .push("Could not parse the managed OSXUtility login LaunchAgent plist.".to_owned());
    }
    let wrong_label = info
        .as_ref()
        .and_then(|info| {
            info.get("Label")
                .and_then(serde_json::Value::as_str)
                .map(|label| label != LOGIN_LABEL)
        })
        .unwrap_or(false);
    let conflict = conflict || wrong_label;
    let missing_label = bytes.is_some()
        && info
            .as_ref()
            .and_then(|info| info.get("Label"))
            .and_then(serde_json::Value::as_str)
            .is_none();
    let configured_executable = info
        .as_ref()
        .and_then(|info| plist_command(info).into_iter().next());
    let missing_startup_argument = info.as_ref().is_some_and(|info| {
        !info
            .get("ProgramArguments")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|arguments| {
                arguments
                    .iter()
                    .any(|argument| argument.as_str() == Some("--startup"))
            })
    });
    let bundle_executable = app_bundle_executable().ok();
    if bundle_executable.is_none() {
        report.warnings.push(
            "The OSXUtility login item requires running from the packaged .app bundle.".to_owned(),
        );
    }
    if conflict {
        report.warnings.push(
            "The managed OSXUtility login LaunchAgent has an unexpected path or conflicting files."
                .to_owned(),
        );
    }
    let command = configured_executable
        .clone()
        .or_else(|| {
            bundle_executable
                .as_ref()
                .map(|path| path.display().to_string())
        })
        .unwrap_or_default();
    let executable = (!command.is_empty()).then(|| command.clone());
    let expected_executable = bundle_executable
        .as_ref()
        .map(|path| path.display().to_string());
    let stale = expected_executable.as_deref().is_none_or(|expected| {
        bytes.is_some()
            && (missing_label
                || configured_executable.as_deref() != Some(expected)
                || missing_startup_argument)
    });
    report.items.push(MacStartupItem {
        label: "OSXUtility Unified".to_owned(),
        program_arguments: (!command.is_empty())
            .then(|| vec![command.clone()])
            .unwrap_or_default(),
        command,
        executable,
        audit_program: configured_executable,
        run_at_load: true,
        keep_alive: false,
        parse_failed: false,
        location: if enabled {
            active_path.display().to_string()
        } else if observed_path.is_some() {
            disabled_path.display().to_string()
        } else {
            active_path.display().to_string()
        },
        kind: MacStartupKind::AppLogin,
        enabled,
        stale,
        active_path,
        disabled_path,
        observed_path,
        fingerprint: bytes.as_deref().map(fingerprint),
        conflict: conflict || wrong_label,
        can_enable: bundle_executable.is_some(),
    });
}

#[cfg(target_os = "macos")]
pub fn set_enabled(item: &MacStartupItem, enabled: bool) -> Result<(), String> {
    verify_item(item)?;
    if item.conflict {
        return Err(
            "Launch item has conflicting active and disabled files; rescan first.".to_owned(),
        );
    }
    if item.kind == MacStartupKind::AppLogin {
        return set_app_login_enabled(item, enabled);
    }
    if item.enabled == enabled {
        return Ok(());
    }
    let source = if item.enabled {
        &item.active_path
    } else {
        &item.disabled_path
    };
    let destination = if enabled {
        &item.active_path
    } else {
        &item.disabled_path
    };
    let domain = launch_domain(item.kind)?;
    if item.kind.is_system() {
        let digest = item
            .fingerprint
            .as_ref()
            .map(hex_digest)
            .ok_or("Launch item fingerprint is unavailable.")?;
        let source_q = shell_path(source)?;
        let destination_q = shell_path(destination)?;
        let guard = shell_fingerprint_guard(&source_q, &digest);
        let command = if enabled {
            format!(
                "{guard} test ! -e {destination_q} && test ! -L {destination_q} || exit 73; /bin/mv -- {source_q} {destination_q} || exit 75; if /bin/launchctl bootstrap {domain} {destination_q}; then exit 0; else /bin/mv -- {destination_q} {source_q} >/dev/null 2>&1 || true; exit 76; fi"
            )
        } else {
            format!(
                "{guard} test ! -e {destination_q} && test ! -L {destination_q} || exit 73; /bin/launchctl bootout {domain} {source_q} >/dev/null 2>&1 || true; if test ! -e {destination_q} && test ! -L {destination_q}; then if /bin/mv -- {source_q} {destination_q}; then exit 0; else /bin/launchctl bootstrap {domain} {source_q} >/dev/null 2>&1 || true; exit 76; fi; else /bin/launchctl bootstrap {domain} {source_q} >/dev/null 2>&1 || true; exit 73; fi"
            )
        };
        return run_authorized_shell(&command);
    }

    if enabled {
        let destination_string = destination
            .to_str()
            .ok_or("Launch item path cannot be represented for launchctl.")?
            .to_owned();
        move_without_replacing(source, destination)
            .map_err(|error| format!("Could not restore launch item: {error}"))?;
        if let Err(error) = launchctl(&["bootstrap", &domain, &destination_string]) {
            return match move_without_replacing(destination, source) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(format!(
                    "{error}; could not restore the disabled launch item: {rollback_error}"
                )),
            };
        }
    } else {
        let source_display = source
            .to_str()
            .ok_or("Launch item path cannot be represented for launchctl.")?
            .to_owned();
        ensure_destination_absent(destination)?;
        let _ = launchctl(&["bootout", &domain, &source_display]);
        if let Err(error) = move_without_replacing(source, destination) {
            let _ = launchctl(&["bootstrap", &domain, &source_display]);
            return Err(format!("Could not disable launch item: {error}"));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn set_app_login_enabled(item: &MacStartupItem, enabled: bool) -> Result<(), String> {
    if item.enabled == enabled && (!enabled || !item.stale) {
        return Ok(());
    }
    let domain = launch_domain(MacStartupKind::UserAgent)?;
    if item.enabled && enabled {
        let active_string = item
            .active_path
            .to_str()
            .ok_or("Login item path cannot be represented for launchctl.")?
            .to_owned();
        let executable = app_bundle_executable()?;
        let previous_bytes = read_startup_file(&item.active_path)?;
        let updated_bytes = app_login_plist(&executable);
        let _ = launchctl(&["bootout", &domain, &active_string]);
        if let Err(error) = atomic_write(&item.active_path, &updated_bytes, true) {
            return match launchctl(&["bootstrap", &domain, &active_string]) {
                Ok(()) => Err(error),
                Err(restore_error) => Err(format!(
                    "{error}; could not reload the previous OSXUtility login item: {restore_error}"
                )),
            };
        }
        if let Err(error) = launchctl(&["bootstrap", &domain, &active_string]) {
            let restore = atomic_write(&item.active_path, &previous_bytes, true)
                .and_then(|()| launchctl(&["bootstrap", &domain, &active_string]));
            return match restore {
                Ok(()) => Err(error),
                Err(restore_error) => Err(format!(
                    "{error}; could not restore the previous OSXUtility login item: {restore_error}"
                )),
            };
        }
        return Ok(());
    }
    if enabled {
        let active_string = item
            .active_path
            .to_str()
            .ok_or("Login item path cannot be represented for launchctl.")?
            .to_owned();
        let executable = app_bundle_executable()?;
        if let Some(source) = &item.observed_path {
            ensure_destination_absent(&item.active_path)?;
            if item.stale {
                atomic_write(source, &app_login_plist(&executable), true)?;
            }
            move_without_replacing(source, &item.active_path)
                .map_err(|error| format!("Could not restore the OSXUtility login item: {error}"))?;
        } else {
            let bytes = app_login_plist(&executable);
            atomic_write(&item.active_path, &bytes, false)?;
        }
        if let Err(error) = launchctl(&["bootstrap", &domain, &active_string]) {
            if item.observed_path.is_some() {
                if let Err(rollback_error) =
                    move_without_replacing(&item.active_path, &item.disabled_path)
                {
                    return Err(format!(
                        "{error}; could not restore the disabled OSXUtility login item: {rollback_error}"
                    ));
                }
            } else {
                if let Err(rollback_error) = std::fs::remove_file(&item.active_path) {
                    return Err(format!(
                        "{error}; could not remove the unregistered login plist: {rollback_error}"
                    ));
                }
            }
            return Err(error);
        }
    } else {
        let active = item
            .active_path
            .to_str()
            .ok_or("Login item path cannot be represented for launchctl.")?
            .to_owned();
        ensure_destination_absent(&item.disabled_path)?;
        let _ = launchctl(&["bootout", &domain, &active]);
        if let Err(error) = move_without_replacing(&item.active_path, &item.disabled_path) {
            let _ = launchctl(&["bootstrap", &domain, &active]);
            return Err(format!(
                "Could not disable the OSXUtility login item: {error}"
            ));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn delete_user_item(item: &MacStartupItem) -> Result<(), String> {
    if item.kind != MacStartupKind::UserAgent {
        return Err(
            "Only user LaunchAgents can be moved to Trash without administrator access.".to_owned(),
        );
    }
    verify_item(item)?;
    if item.conflict {
        return Err(
            "Launch item has conflicting active and disabled files; rescan first.".to_owned(),
        );
    }
    let path = item
        .observed_path
        .as_deref()
        .ok_or("Launch item is no longer available; rescan first.")?;
    let domain = launch_domain(MacStartupKind::UserAgent)?;
    if item.enabled {
        let path_string = path
            .to_str()
            .ok_or("Launch item path cannot be represented for launchctl.")?
            .to_owned();
        let _ = launchctl(&["bootout", &domain, &path_string]);
    }
    if let Err(error) = trash::delete(path) {
        if item.enabled {
            let path_string = path
                .to_str()
                .ok_or("Launch item path cannot be represented for launchctl.")?
                .to_owned();
            let _ = launchctl(&["bootstrap", &domain, &path_string]);
        }
        return Err(format!("Could not move launch item to Trash: {error}"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn delete_system_item(item: &MacStartupItem) -> Result<(), String> {
    if !item.kind.is_system() {
        return Err("This operation is only for system launch items.".to_owned());
    }
    verify_item(item)?;
    if item.conflict {
        return Err(
            "Launch item has conflicting active and disabled files; rescan first.".to_owned(),
        );
    }
    let source = item
        .observed_path
        .as_deref()
        .ok_or("Launch item is no longer available; rescan first.")?;
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(source)
        .map_err(|error| format!("Could not inspect system launch item: {error}"))?;
    if metadata.nlink() > 1 {
        return Err(
            "Hard-linked system launch items cannot be moved to the user Trash.".to_owned(),
        );
    }
    let digest = item
        .fingerprint
        .as_ref()
        .map(hex_digest)
        .ok_or("Launch item fingerprint is unavailable.")?;
    let (trash_directory, trash_path, uid) = create_user_trash_target(source)?;
    let source_q = shell_path(source)?;
    let trash_directory_q = shell_path(&trash_directory)?;
    let trash_path_q = shell_path(&trash_path)?;
    let uid_q = shell_quote(&uid);
    let guard = shell_fingerprint_guard(&source_q, &digest);
    let hardlink_guard = format!("test \"$(/usr/bin/stat -f %l {source_q})\" = '1' || exit 74;");
    let domain = launch_domain(item.kind)?;
    let bootout = if item.enabled {
        format!("/bin/launchctl bootout {domain} {source_q} >/dev/null 2>&1 || true; ")
    } else {
        String::new()
    };
    let reload = if item.enabled {
        format!("/bin/launchctl bootstrap {domain} {source_q} >/dev/null 2>&1 || true; ")
    } else {
        String::new()
    };
    run_authorized_shell(&format!(
        "{guard} {hardlink_guard} {bootout} test -d {trash_directory_q} && test ! -L {trash_directory_q} && test \"$(/usr/bin/stat -f %u {trash_directory_q})\" = {uid_q} && test \"$(/usr/bin/stat -f %Lp {trash_directory_q})\" = '700' || exit 73; test ! -e {trash_path_q} && test ! -L {trash_path_q} || exit 73; if /bin/mv -- {source_q} {trash_path_q} && /usr/sbin/chown {uid_q} {trash_path_q}; then exit 0; else if test -e {trash_path_q} && test ! -e {source_q}; then /bin/mv -- {trash_path_q} {source_q} >/dev/null 2>&1 || true; fi; {reload} exit 76; fi"
    ))
}

#[cfg(target_os = "macos")]
fn verify_item(item: &MacStartupItem) -> Result<(), String> {
    match (&item.observed_path, item.fingerprint) {
        (Some(path), Some(expected)) => {
            if !is_regular_file(path) {
                return Err(
                    "Launch item is missing or is no longer a regular file; rescan first."
                        .to_owned(),
                );
            }
            if fingerprint(&read_startup_file(path)?) != expected {
                return Err(
                    "Launch item changed after the scan; rescan before changing it.".to_owned(),
                );
            }
        }
        (None, None) => {
            if path_exists_without_links(&item.active_path)?
                || path_exists_without_links(&item.disabled_path)?
            {
                return Err("A launch item appeared after the scan; rescan first.".to_owned());
            }
        }
        _ => return Err("Launch item scan state is incomplete; rescan first.".to_owned()),
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn read_if_regular(path: &Path) -> Option<Vec<u8>> {
    is_regular_file(path)
        .then(|| read_startup_file(path).ok())
        .flatten()
}

#[cfg(target_os = "macos")]
fn read_startup_file(path: &Path) -> Result<Vec<u8>, String> {
    read_startup_file_with_link_policy(path, false)
}

#[cfg(target_os = "macos")]
fn read_startup_file_for_scan(path: &Path, follow_symlinks: bool) -> Result<Vec<u8>, String> {
    read_startup_file_with_link_policy(path, follow_symlinks)
}

#[cfg(target_os = "macos")]
fn read_startup_file_with_link_policy(
    path: &Path,
    follow_symlinks: bool,
) -> Result<Vec<u8>, String> {
    let metadata = if follow_symlinks {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    }
    .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_PLIST_BYTES {
        return Err(format!("Unsupported launch item file: {}", path.display()));
    }
    let file = std::fs::File::open(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_PLIST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_PLIST_BYTES {
        return Err(format!(
            "Launch item grew beyond the size limit: {}",
            path.display()
        ));
    }
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn is_regular_file_for_scan(path: &Path, follow_symlinks: bool) -> bool {
    let metadata = if follow_symlinks {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    };
    metadata.is_ok_and(|metadata| metadata.file_type().is_file())
}

#[cfg(target_os = "macos")]
fn plist_dictionary(bytes: &[u8]) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let Some(input) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let input_bytes = bytes.to_vec();
    let input_writer = std::thread::spawn(move || {
        let mut input = input;
        input.write_all(&input_bytes)
    });
    let output_reader = std::thread::spawn(move || {
        let mut output = Vec::new();
        stdout
            .take(MAX_PLIST_JSON_BYTES as u64 + 1)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PLIST_COMMAND_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = input_writer.join();
                let _ = output_reader.join();
                return None;
            }
        }
    };
    let input_result = input_writer.join().ok()?;
    let output_result = output_reader.join().ok()?;
    if !status.success() || input_result.is_err() {
        return None;
    }
    let output = output_result.ok()?;
    if output.len() > MAX_PLIST_JSON_BYTES {
        return None;
    }
    serde_json::from_slice::<serde_json::Value>(&output)
        .ok()?
        .as_object()
        .cloned()
}

#[cfg(target_os = "macos")]
fn plist_command(info: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    if let Some(arguments) = info
        .get("ProgramArguments")
        .and_then(serde_json::Value::as_array)
    {
        let arguments = arguments
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .take(128)
            .collect::<Vec<_>>();
        if !arguments.is_empty() {
            return arguments;
        }
    }
    info.get("Program")
        .and_then(serde_json::Value::as_str)
        .map(|program| vec![program.to_owned()])
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn plist_audit_program(info: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    info.get("Program")
        .and_then(serde_json::Value::as_str)
        .filter(|program| !program.is_empty())
        .or_else(|| {
            info.get("ProgramArguments")
                .and_then(serde_json::Value::as_array)
                .and_then(|arguments| arguments.first())
                .and_then(serde_json::Value::as_str)
                .filter(|program| !program.is_empty())
        })
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn plist_value_is_truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(value) => *value,
        serde_json::Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        serde_json::Value::String(value) => !value.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

#[cfg(target_os = "macos")]
fn mac_executable_exists(program: &str) -> bool {
    let path = PathBuf::from(program);
    if path.is_absolute() || program.contains('/') {
        return is_executable_file(&path);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|directory| is_executable_file(&directory.join(program)))
}

#[cfg(target_os = "macos")]
fn mac_executable_candidate(program: &str) -> String {
    let expanded = if program == "~" || program.starts_with("~/") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| {
                if program == "~" {
                    home
                } else {
                    home.join(program.trim_start_matches("~/"))
                }
            })
            .unwrap_or_else(|| PathBuf::from(program))
    } else {
        PathBuf::from(program)
    };
    if expanded.is_absolute() {
        return expanded.display().to_string();
    }
    let fixed_directories = [
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
        "/opt/local/bin",
        "/opt/homebrew/bin",
    ];
    let fixed_candidate = fixed_directories
        .iter()
        .map(|directory| PathBuf::from(directory).join(&expanded))
        .find(|candidate| is_executable_file(candidate))
        .unwrap_or(expanded);
    fixed_candidate.display().to_string()
}

#[cfg(all(target_os = "macos", unix))]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(all(target_os = "macos", unix)))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(target_os = "macos")]
fn app_bundle_executable() -> Result<PathBuf, String> {
    let executable =
        std::env::current_exe().map_err(|error| format!("Could not locate OSXUtility: {error}"))?;
    let macos_directory = executable
        .parent()
        .ok_or("OSXUtility executable is not inside an app bundle.")?;
    let contents_directory = macos_directory
        .parent()
        .ok_or("OSXUtility executable is not inside an app bundle.")?;
    let bundle = contents_directory
        .parent()
        .ok_or("OSXUtility executable is not inside an app bundle.")?;
    let executable_string = executable
        .to_str()
        .ok_or("OSXUtility app path cannot be represented in a login plist.")?;
    if executable_string.chars().any(char::is_control) {
        return Err("OSXUtility app path contains unsupported control characters.".to_owned());
    }
    if bundle.extension().and_then(|value| value.to_str()) != Some("app")
        || contents_directory
            .file_name()
            .and_then(|value| value.to_str())
            != Some("Contents")
        || macos_directory.file_name().and_then(|value| value.to_str()) != Some("MacOS")
    {
        return Err(
            "OSXUtility login item requires launching from a packaged .app bundle.".to_owned(),
        );
    }
    let info_path = contents_directory.join("Info.plist");
    let info_bytes = read_startup_file(&info_path)?;
    let info = plist_dictionary(&info_bytes).ok_or("Could not read the app bundle Info.plist.")?;
    if info
        .get("CFBundleIdentifier")
        .and_then(serde_json::Value::as_str)
        != Some("com.yumore.osxutility.unified")
    {
        return Err("This app bundle is not the OSXUtility Unified application.".to_owned());
    }
    if !is_executable_file(&executable) {
        return Err("OSXUtility app executable is not executable.".to_owned());
    }
    Ok(executable)
}

#[cfg(target_os = "macos")]
fn app_login_plist(executable: &Path) -> Vec<u8> {
    let executable = xml_escape(&executable.display().to_string());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{LOGIN_LABEL}</string><key>ProgramArguments</key><array><string>{executable}</string><string>--startup</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><false/><key>LimitLoadToSessionType</key><string>Aqua</string></dict></plist>\n"
    )
    .into_bytes()
}

#[cfg(target_os = "macos")]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "macos")]
fn launch_domain(kind: MacStartupKind) -> Result<String, String> {
    if kind == MacStartupKind::SystemDaemon {
        return Ok("system".to_owned());
    }
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|error| format!("Could not determine the current user ID: {error}"))?;
    if !output.status.success() {
        return Err("Could not determine the current user ID.".to_owned());
    }
    let uid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if uid.is_empty() || !uid.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("The current user ID is invalid.".to_owned());
    }
    Ok(format!("gui/{uid}"))
}

#[cfg(target_os = "macos")]
fn launchctl(arguments: &[&str]) -> Result<(), String> {
    let output = Command::new("/bin/launchctl")
        .args(arguments)
        .output()
        .map_err(|error| format!("Could not run launchctl: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "launchctl {} failed ({}): {}",
            arguments.first().copied().unwrap_or("command"),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn run_authorized_shell(command: &str) -> Result<(), String> {
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        applescript_escape(command)
    );
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .map_err(|error| format!("Could not request administrator authorization: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(if message.is_empty() {
            "Administrator-authorized operation failed.".to_owned()
        } else {
            format!("Administrator-authorized operation failed: {message}")
        })
    }
}

#[cfg(target_os = "macos")]
fn create_user_trash_target(source: &Path) -> Result<(PathBuf, PathBuf, String), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let trash_directory = home.join(".Trash");
    match std::fs::symlink_metadata(&trash_directory) {
        Ok(metadata) if metadata.file_type().is_dir() => {
            if metadata.uid() != current_uid()? {
                return Err("The current user's Trash folder has unexpected ownership.".to_owned());
            }
            if metadata.permissions().mode() & 0o777 != 0o700 {
                return Err("The current user's Trash folder must have private 0700 permissions for an administrator move.".to_owned());
            }
        }
        Ok(_) => return Err("The current user's Trash path is not a real directory.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&trash_directory).map_err(|error| {
                format!("Could not create {}: {error}", trash_directory.display())
            })?;
            std::fs::set_permissions(&trash_directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("Could not secure the Trash folder: {error}"))?;
        }
        Err(error) => return Err(format!("Could not inspect Trash folder: {error}")),
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random)
        .map_err(|error| format!("Could not generate a Trash name: {error}"))?;
    let token = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("launch-item.plist");
    let target = trash_directory.join(format!("{token}-{filename}"));
    let uid = current_uid()?.to_string();
    Ok((trash_directory, target, uid))
}

#[cfg(target_os = "macos")]
fn current_uid() -> Result<u32, String> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|error| format!("Could not determine the current user ID: {error}"))?;
    if !output.status.success() {
        return Err("Could not determine the current user ID.".to_owned());
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|error| format!("Could not parse the current user ID: {error}"))
}

#[cfg(target_os = "macos")]
fn shell_fingerprint_guard(path_q: &str, digest: &str) -> String {
    format!(
        "test -f {path_q} && test ! -L {path_q} && [ \"$(/usr/bin/shasum -a 256 {path_q} | /usr/bin/awk '{{print $1}}')\" = '{}' ] || exit 74;",
        shell_quote(digest)
    )
}

#[cfg(target_os = "macos")]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn shell_path(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .ok_or("Launch item path cannot be represented by the authorization command.")?;
    if value.chars().any(char::is_control) {
        return Err("Launch item path contains unsupported control characters.".to_owned());
    }
    Ok(shell_quote(value))
}

#[cfg(target_os = "macos")]
fn applescript_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(target_os = "macos")]
fn hex_digest(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(target_os = "macos")]
fn fingerprint(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[cfg(target_os = "macos")]
fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

#[cfg(target_os = "macos")]
fn path_exists_without_links(path: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
}

#[cfg(target_os = "macos")]
fn ensure_destination_absent(path: &Path) -> Result<(), String> {
    if path_exists_without_links(path)? {
        Err(format!("Destination already exists: {}", path.display()))
    } else {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn move_without_replacing(source: &Path, destination: &Path) -> Result<(), String> {
    if !is_regular_file(source) {
        return Err("Launch item is no longer a regular file; rescan first.".to_owned());
    }
    ensure_destination_absent(destination)?;
    std::fs::hard_link(source, destination)
        .map_err(|error| format!("Could not reserve the launch item destination: {error}"))?;
    if let Err(error) = std::fs::remove_file(source) {
        let cleanup = std::fs::remove_file(destination);
        return Err(match cleanup {
            Ok(()) => format!("Could not remove the old launch item path: {error}"),
            Err(cleanup_error) => format!(
                "Could not remove the old launch item path: {error}; could not remove the temporary link: {cleanup_error}"
            ),
        });
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn atomic_write(path: &Path, bytes: &[u8], replace_existing: bool) -> Result<(), String> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or("Login item path has no parent directory.")?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    if replace_existing {
        if !is_regular_file(path) {
            return Err("Login item file is no longer a regular file; rescan first.".to_owned());
        }
    } else {
        ensure_destination_absent(path)?;
    }
    let permissions = std::fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not create login item file: {error}"))?;
    temporary
        .write_all(bytes)
        .map_err(|error| format!("Could not write login item file: {error}"))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not flush login item file: {error}"))?;
    if let Some(permissions) = permissions {
        temporary
            .as_file()
            .set_permissions(permissions)
            .map_err(|error| format!("Could not preserve login item permissions: {error}"))?;
    }
    let persisted = if replace_existing {
        temporary.persist(path).map(|_| ())
    } else {
        temporary.persist_noclobber(path).map(|_| ())
    };
    persisted.map_err(|error| format!("Could not install login item file: {}", error.error))?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn scan() -> Result<MacStartupReport, String> {
    Err("macOS LaunchAgents are not available on this platform.".to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn set_enabled(_: &MacStartupItem, _: bool) -> Result<(), String> {
    Err("macOS LaunchAgents are not available on this platform.".to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn delete_user_item(_: &MacStartupItem) -> Result<(), String> {
    Err("macOS LaunchAgents are not available on this platform.".to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn delete_system_item(_: &MacStartupItem) -> Result<(), String> {
    Err("macOS LaunchAgents are not available on this platform.".to_owned())
}
