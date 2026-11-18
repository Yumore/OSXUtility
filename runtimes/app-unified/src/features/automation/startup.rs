#[cfg(windows)]
use app_core::kudu_startup::KuduStartupProvider;
use app_core::kudu_startup::{StartupBootTrace, StartupItem, StartupScanReport};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[cfg(target_os = "linux")]
fn set_linux_application_autostart(enabled: bool) -> Result<(), String> {
    const ENTRY_NAME: &str = "osxutility-unified.desktop";
    const OWNERSHIP_MARKER: &[u8] = b"X-OSXUtility-Managed=true\n";

    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|home| home.join(".config"))
        })
        .ok_or("Neither an absolute XDG_CONFIG_HOME nor HOME is available.")?;
    let entry_path = config_home.join("autostart").join(ENTRY_NAME);
    if enabled {
        let replace_existing = match std::fs::symlink_metadata(&entry_path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(format!("Could not inspect {}: {error}", entry_path.display()))
            }
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(
                    "The OSXUtility autostart destination is not a regular file; it was left unchanged."
                        .to_owned(),
                )
            }
            Ok(metadata) if metadata.len() > MAX_LINUX_DESKTOP_BYTES => {
                return Err(
                    "The OSXUtility autostart destination exceeds the file-size limit; it was left unchanged."
                        .to_owned(),
                )
            }
            Ok(_) => {
                let existing = std::fs::read(&entry_path).map_err(|error| {
                    format!("Could not read {}: {error}", entry_path.display())
                })?;
                if !existing
                    .windows(OWNERSHIP_MARKER.len())
                    .any(|window| window == OWNERSHIP_MARKER)
                {
                    return Err(
                        "The existing autostart entry is not marked as managed by OSXUtility; it was left unchanged."
                            .to_owned(),
                    );
                }
                true
            }
        };
        let executable = std::env::current_exe()
            .map_err(|error| format!("Could not locate OSXUtility: {error}"))?;
        if !executable.is_absolute() || !linux_executable_file(&executable) {
            return Err("The OSXUtility executable is not an absolute executable file.".to_owned());
        }
        let executable = executable
            .to_str()
            .ok_or("The OSXUtility executable path is not valid UTF-8.")?;
        if executable.chars().any(char::is_control) {
            return Err(
                "The OSXUtility executable path contains unsupported characters.".to_owned(),
            );
        }
        let quoted = executable
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
        let mut contents = format!(
            "[Desktop Entry]\nType=Application\nName=OSXUtility\nExec=\"{quoted}\" --startup\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
        )
        .into_bytes();
        contents.extend_from_slice(OWNERSHIP_MARKER);
        atomic_write_linux_file(&entry_path, &contents, replace_existing)
    } else {
        match std::fs::symlink_metadata(&entry_path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not inspect {}: {error}", entry_path.display())),
            Ok(metadata) if !metadata.file_type().is_file() => Err(
                "The OSXUtility autostart entry is not a regular file; it was left unchanged."
                    .to_owned(),
            ),
            Ok(metadata) if metadata.len() > MAX_LINUX_DESKTOP_BYTES => Err(
                "The OSXUtility autostart entry exceeds the file-size limit; it was left unchanged."
                    .to_owned(),
            ),
            Ok(_) => {
                let contents = std::fs::read(&entry_path).map_err(|error| {
                    format!("Could not read {}: {error}", entry_path.display())
                })?;
                if !contents
                    .windows(OWNERSHIP_MARKER.len())
                    .any(|window| window == OWNERSHIP_MARKER)
                {
                    return Err(
                        "The existing autostart entry is not marked as managed by OSXUtility; it was left unchanged."
                            .to_owned(),
                    );
                }
                std::fs::remove_file(&entry_path)
                    .map_err(|error| format!("Could not remove {}: {error}", entry_path.display()))
            }
        }
    }
}

pub fn supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

pub fn scan() -> Result<StartupScanReport, String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.scan()
    }
    #[cfg(not(windows))]
    {
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}

pub fn boot_trace() -> Result<StartupBootTrace, String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.boot_trace()
    }
    #[cfg(not(windows))]
    {
        Ok(StartupBootTrace::default())
    }
}

pub fn set_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.set_enabled(item, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (item, enabled);
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}

pub fn delete(item: &StartupItem) -> Result<(), String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.delete(item)
    }
    #[cfg(not(windows))]
    {
        let _ = item;
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}

pub fn register_ccleaner_application_autostart() -> Result<(), String> {
    #[cfg(windows)]
    {
        app_platform_windows::register_ccleaner_application_autostart()
    }
    #[cfg(not(windows))]
    {
        Err("Application logon task registration is only available on Windows.".to_owned())
    }
}

pub fn set_application_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        app_platform_windows::set_osxutility_application_autostart(enabled)
    }
    #[cfg(target_os = "macos")]
    {
        crate::service_management::with_main_app_login_item_unregistered(|| {
            let report = crate::startup_macos::scan()?;
            let item = report
                .items
                .iter()
                .find(|item| item.kind == crate::startup_macos::MacStartupKind::AppLogin)
                .ok_or("The OSXUtility login item was not present in the startup scan.")?;
            crate::startup_macos::set_enabled(item, enabled)
        })
    }
    #[cfg(target_os = "linux")]
    {
        set_linux_application_autostart(enabled)
    }
}

#[derive(Clone)]
pub struct LinuxStartupItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub location: String,
    pub enabled: bool,
    pub stale: bool,
    pub user_owned: bool,
    pub source: String,
    effective_path: PathBuf,
    system_path: Option<PathBuf>,
    user_directory: PathBuf,
    user_override: bool,
    fingerprint: LinuxFingerprint,
    system_fingerprint: Option<LinuxFingerprint>,
}

#[derive(Clone, Default)]
pub struct LinuxStartupReport {
    pub items: Vec<LinuxStartupItem>,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LinuxFingerprint {
    size: u64,
    digest: [u8; 32],
}

struct DesktopEntry {
    name: Option<String>,
    exec: Option<String>,
    try_exec: Option<String>,
    hidden: Option<bool>,
    gnome_enabled: Option<bool>,
}

const MAX_LINUX_STARTUP_FILES: usize = 20_000;
const MAX_LINUX_CONFIG_DIRECTORIES: usize = 64;
const MAX_LINUX_DESKTOP_BYTES: u64 = 1_000_000;
const MAX_LINUX_STARTUP_SCAN_BYTES: u64 = 64 * 1024 * 1024;

pub fn scan_linux() -> Result<LinuxStartupReport, String> {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|home| home.join(".config"))
        })
        .ok_or("Neither an absolute XDG_CONFIG_HOME nor HOME is available.")?;
    let user_directory = config_home.join("autostart");
    let (system_directories, directories_truncated) = linux_system_config_directories();
    let mut report = LinuxStartupReport::default();
    if directories_truncated {
        report.truncated = true;
        report.warnings.push(format!(
            "Only the first {MAX_LINUX_CONFIG_DIRECTORIES} XDG system configuration directories were scanned."
        ));
    }
    let mut scan_bytes = 0_u64;
    let mut system_items = std::collections::BTreeMap::new();
    for directory in &system_directories {
        let entries = match std::fs::read_dir(directory.join("autostart")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                report.truncated = true;
                report.warnings.push(format!(
                    "Could not read {}: {error}",
                    directory.join("autostart").display()
                ));
                continue;
            }
        };
        for entry in entries {
            if system_items.len() >= MAX_LINUX_STARTUP_FILES {
                report.truncated = true;
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    report.truncated = true;
                    report
                        .warnings
                        .push(format!("Could not read a startup entry: {error}"));
                    continue;
                }
            };
            let path = entry.path();
            if !is_desktop_file(&path) || !is_regular_file(&path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            system_items.entry(name.to_owned()).or_insert(path);
        }
    }

    let mut user_items = std::collections::BTreeMap::new();
    match std::fs::read_dir(&user_directory) {
        Ok(entries) => {
            for entry in entries {
                if user_items.len() >= MAX_LINUX_STARTUP_FILES {
                    report.truncated = true;
                    break;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        report.truncated = true;
                        report
                            .warnings
                            .push(format!("Could not read a user startup entry: {error}"));
                        continue;
                    }
                };
                let path = entry.path();
                if !is_desktop_file(&path) || !is_regular_file(&path) {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                user_items.insert(name.to_owned(), path);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            report.truncated = true;
            report.warnings.push(format!(
                "Could not read {}: {error}",
                user_directory.display()
            ));
        }
    }

    let names: std::collections::BTreeSet<String> = system_items
        .keys()
        .chain(user_items.keys())
        .cloned()
        .collect();
    if names.len() > MAX_LINUX_STARTUP_FILES {
        report.truncated = true;
    }
    for name in names.into_iter().take(MAX_LINUX_STARTUP_FILES) {
        let system_path = system_items.get(&name).cloned();
        let user_path = user_items.get(&name).cloned();
        let Some(effective_path) = user_path.clone().or_else(|| system_path.clone()) else {
            continue;
        };
        let effective_bytes = match read_linux_desktop(&effective_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                report.truncated = true;
                report.warnings.push(error);
                continue;
            }
        };
        scan_bytes = scan_bytes.saturating_add(effective_bytes.len() as u64);
        if scan_bytes > MAX_LINUX_STARTUP_SCAN_BYTES {
            report.truncated = true;
            report
                .warnings
                .push("The XDG autostart scan reached its total file-size limit.".to_owned());
            break;
        }
        let effective_entry = parse_desktop_entry(&effective_bytes);
        let (system_entry, system_fingerprint) = match system_path.as_ref() {
            Some(path) if path == &effective_path => (
                Some(parse_desktop_entry(&effective_bytes)),
                Some(linux_fingerprint(&effective_bytes)),
            ),
            Some(path) => match read_linux_desktop(path) {
                Ok(bytes) => (
                    {
                        scan_bytes = scan_bytes.saturating_add(bytes.len() as u64);
                        Some(parse_desktop_entry(&bytes))
                    },
                    Some(linux_fingerprint(&bytes)),
                ),
                Err(error) => {
                    report.truncated = true;
                    report.warnings.push(error);
                    continue;
                }
            },
            None => (None, None),
        };
        if scan_bytes > MAX_LINUX_STARTUP_SCAN_BYTES {
            report.truncated = true;
            report
                .warnings
                .push("The XDG autostart scan reached its total file-size limit.".to_owned());
            break;
        }
        let name_value = effective_entry
            .name
            .as_ref()
            .filter(|value| !value.is_empty())
            .or_else(|| system_entry.as_ref().and_then(|entry| entry.name.as_ref()))
            .cloned()
            .unwrap_or_else(|| name.trim_end_matches(".desktop").to_owned());
        let command = effective_entry
            .exec
            .as_ref()
            .filter(|value| !value.is_empty())
            .or_else(|| system_entry.as_ref().and_then(|entry| entry.exec.as_ref()))
            .cloned()
            .unwrap_or_default();
        let try_exec = effective_entry
            .try_exec
            .as_ref()
            .filter(|value| !value.is_empty())
            .or_else(|| {
                system_entry
                    .as_ref()
                    .and_then(|entry| entry.try_exec.as_ref())
                    .filter(|value| !value.is_empty())
            });
        let hidden = effective_entry
            .hidden
            .or_else(|| system_entry.as_ref().and_then(|entry| entry.hidden))
            .unwrap_or(false);
        let gnome_disabled = linux_gnome_autostart_active()
            && effective_entry
                .gnome_enabled
                .or_else(|| system_entry.as_ref().and_then(|entry| entry.gnome_enabled))
                == Some(false);
        let fingerprint = linux_fingerprint(&effective_bytes);
        let user_owned = system_path.is_none();
        report.items.push(LinuxStartupItem {
            id: name.clone(),
            name: name_value,
            command,
            location: effective_path.display().to_string(),
            enabled: !hidden && !gnome_disabled,
            stale: try_exec.is_some_and(|command| !linux_executable_exists(command)),
            user_owned,
            source: if system_path.is_some() {
                if user_path.is_some() {
                    "System entry with user override".to_owned()
                } else {
                    "System entry".to_owned()
                }
            } else {
                "User autostart entry".to_owned()
            },
            effective_path,
            system_path,
            user_directory: user_directory.clone(),
            user_override: user_path.is_some(),
            fingerprint,
            system_fingerprint,
        });
    }
    report
        .items
        .sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    Ok(report)
}

pub fn set_linux_enabled(item: &LinuxStartupItem, enabled: bool) -> Result<(), String> {
    verify_linux_startup_item(item)?;
    if item.system_path.is_some() {
        if enabled {
            let system_bytes = read_linux_desktop(
                item.system_path
                    .as_deref()
                    .ok_or("System startup entry is no longer available.")?,
            )?;
            let system_entry = parse_desktop_entry(&system_bytes);
            let system_disabled = system_entry.hidden == Some(true)
                || (linux_gnome_autostart_active() && system_entry.gnome_enabled == Some(false));
            if !item.user_override {
                if system_disabled {
                    write_linux_user_override(
                        item,
                        b"[Desktop Entry]\nHidden=false\nX-GNOME-Autostart-enabled=true\n",
                    )?;
                }
                return Ok(());
            }
            let bytes = read_linux_desktop(&item.effective_path)?;
            if is_hidden_only_override(&bytes) && !system_disabled {
                std::fs::remove_file(&item.effective_path)
                    .map_err(|error| format!("Could not remove the startup override: {error}"))?;
            } else {
                atomic_write_linux_file(
                    &item.effective_path,
                    &set_desktop_enabled(&bytes, true),
                    true,
                )?;
            }
        } else if item.user_override {
            let bytes = read_linux_desktop(&item.effective_path)?;
            atomic_write_linux_file(
                &item.effective_path,
                &set_desktop_enabled(&bytes, false),
                true,
            )?;
        } else {
            write_linux_user_override(item, b"[Desktop Entry]\nHidden=true\n")?;
        }
    } else {
        let bytes = read_linux_desktop(&item.effective_path)?;
        atomic_write_linux_file(
            &item.effective_path,
            &set_desktop_enabled(&bytes, enabled),
            true,
        )?;
    }
    Ok(())
}

fn write_linux_user_override(item: &LinuxStartupItem, contents: &[u8]) -> Result<(), String> {
    let override_path = item.user_directory.join(&item.id);
    std::fs::create_dir_all(&item.user_directory).map_err(|error| {
        format!(
            "Could not create {}: {error}",
            item.user_directory.display()
        )
    })?;
    if path_exists_without_following_links(&override_path)? {
        return Err("A user startup override appeared after the scan; rescan first.".to_owned());
    }
    atomic_write_linux_file(&override_path, contents, false)
}

pub fn delete_linux_user_entry(item: &LinuxStartupItem) -> Result<(), String> {
    if !item.user_owned {
        return Err("System startup entries cannot be removed from this page.".to_owned());
    }
    verify_linux_startup_item(item)?;
    trash::delete(&item.effective_path)
        .map_err(|error| format!("Could not move startup entry to Trash: {error}"))
}

fn verify_linux_startup_item(item: &LinuxStartupItem) -> Result<(), String> {
    if !is_regular_file(&item.effective_path) {
        return Err(
            "Startup entry is missing or is no longer a regular file; rescan first.".to_owned(),
        );
    }
    let current = read_linux_desktop(&item.effective_path)?;
    if linux_fingerprint(&current) != item.fingerprint {
        return Err("Startup entry changed after the scan; rescan before changing it.".to_owned());
    }
    if let (Some(system_path), Some(expected)) = (&item.system_path, &item.system_fingerprint) {
        let current_system = read_linux_desktop(system_path)?;
        if linux_fingerprint(&current_system) != *expected {
            return Err("System startup entry changed after the scan; rescan first.".to_owned());
        }
    }
    Ok(())
}

fn linux_system_config_directories() -> (Vec<PathBuf>, bool) {
    let directories = std::env::var_os("XDG_CONFIG_DIRS")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|path| path.is_absolute())
                .collect()
        })
        .filter(|paths: &Vec<PathBuf>| !paths.is_empty())
        .unwrap_or_else(|| vec![PathBuf::from("/etc/xdg")]);
    let truncated = directories.len() > MAX_LINUX_CONFIG_DIRECTORIES;
    (
        directories
            .into_iter()
            .take(MAX_LINUX_CONFIG_DIRECTORIES)
            .collect(),
        truncated,
    )
}

fn linux_gnome_autostart_active() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|desktops| {
            desktops
                .split(':')
                .any(|desktop| desktop.to_ascii_lowercase().contains("gnome"))
        })
        .unwrap_or(false)
}

fn is_desktop_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("desktop")
}

fn is_regular_file(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

fn path_exists_without_following_links(path: &std::path::Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
}

fn read_linux_desktop(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_LINUX_DESKTOP_BYTES {
        return Err(format!(
            "Startup file is not a supported regular file: {}",
            path.display()
        ));
    }
    use std::io::Read;
    let file = std::fs::File::open(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_LINUX_DESKTOP_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_LINUX_DESKTOP_BYTES {
        return Err(format!(
            "Startup file grew beyond its size limit: {}",
            path.display()
        ));
    }
    Ok(bytes)
}

fn parse_desktop_entry(bytes: &[u8]) -> DesktopEntry {
    let contents = String::from_utf8_lossy(bytes);
    let mut in_desktop_entry = false;
    let mut result = DesktopEntry {
        name: None,
        exec: None,
        try_exec: None,
        hidden: None,
        gnome_enabled: None,
    };
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Name" => result.name = Some(desktop_unescape(value)),
            "Exec" => result.exec = Some(desktop_unescape(value)),
            "TryExec" => result.try_exec = Some(desktop_unescape(value)),
            "Hidden" => result.hidden = parse_desktop_bool(value),
            "X-GNOME-Autostart-enabled" => {
                result.gnome_enabled = parse_desktop_bool(value);
            }
            _ => {}
        }
    }
    result
}

fn parse_desktop_bool(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn desktop_unescape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            match characters.next() {
                Some('s') => output.push(' '),
                Some('n') => output.push('\n'),
                Some('t') => output.push('\t'),
                Some('r') => output.push('\r'),
                Some('\\') => output.push('\\'),
                Some(other) => {
                    output.push('\\');
                    output.push(other);
                }
                None => output.push('\\'),
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn linux_executable_exists(command: &str) -> bool {
    let command = command.trim();
    if command.is_empty() {
        return false;
    }
    let path = PathBuf::from(command);
    if path.is_absolute() || command.contains('/') {
        return linux_executable_file(&path);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|directory| linux_executable_file(&directory.join(command)))
}

#[cfg(unix)]
fn linux_executable_file(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn linux_executable_file(path: &std::path::Path) -> bool {
    path.is_file()
}

fn linux_fingerprint(bytes: &[u8]) -> LinuxFingerprint {
    LinuxFingerprint {
        size: bytes.len() as u64,
        digest: Sha256::digest(bytes).into(),
    }
}

fn is_hidden_only_override(bytes: &[u8]) -> bool {
    let contents = String::from_utf8_lossy(bytes);
    let mut desktop_entry = false;
    let mut seen_hidden = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            if line == "[Desktop Entry]" {
                desktop_entry = true;
            } else {
                return false;
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if !desktop_entry
            || key != "Hidden"
            || !value.trim().eq_ignore_ascii_case("true")
            || seen_hidden
        {
            return false;
        }
        seen_hidden = true;
    }
    seen_hidden
}

fn set_desktop_enabled(contents: &[u8], enabled: bool) -> Vec<u8> {
    let text = String::from_utf8_lossy(contents);
    let mut output = Vec::new();
    let mut in_desktop_entry = false;
    let mut found_section = false;
    let mut wrote_hidden = false;
    for line in text.lines() {
        if line.trim() == "[Desktop Entry]" {
            in_desktop_entry = true;
            found_section = true;
            output.extend_from_slice(line.as_bytes());
            output.push(b'\n');
            output.extend_from_slice(if enabled {
                b"Hidden=false\n"
            } else {
                b"Hidden=true\n"
            });
            if enabled {
                output.extend_from_slice(b"X-GNOME-Autostart-enabled=true\n");
            }
            wrote_hidden = true;
            continue;
        }
        if in_desktop_entry && line.trim().starts_with('[') && line.trim().ends_with(']') {
            if !wrote_hidden {
                output.extend_from_slice(if enabled {
                    b"Hidden=false\n"
                } else {
                    b"Hidden=true\n"
                });
                wrote_hidden = true;
            }
            in_desktop_entry = false;
        }
        if in_desktop_entry {
            if line.trim_start().starts_with("Hidden=") {
                continue;
            }
            if enabled && line.trim_start().starts_with("X-GNOME-Autostart-enabled=") {
                continue;
            }
        }
        output.extend_from_slice(line.as_bytes());
        output.push(b'\n');
    }
    if !found_section {
        output.extend_from_slice(b"[Desktop Entry]\n");
        output.extend_from_slice(if enabled {
            b"Hidden=false\nX-GNOME-Autostart-enabled=true\n"
        } else {
            b"Hidden=true\n"
        });
    } else if in_desktop_entry && !wrote_hidden {
        output.extend_from_slice(if enabled {
            b"Hidden=false\n"
        } else {
            b"Hidden=true\n"
        });
    }
    output
}

fn atomic_write_linux_file(
    path: &std::path::Path,
    bytes: &[u8],
    replace_existing: bool,
) -> Result<(), String> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or("Startup entry has no parent directory.")?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    let permissions = std::fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not create a temporary startup file: {error}"))?;
    temporary
        .write_all(bytes)
        .map_err(|error| format!("Could not write startup settings: {error}"))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not flush startup settings: {error}"))?;
    if let Some(permissions) = permissions {
        temporary
            .as_file()
            .set_permissions(permissions)
            .map_err(|error| format!("Could not preserve startup file permissions: {error}"))?;
    }
    let persisted = if replace_existing {
        temporary.persist(path).map(|_| ())
    } else {
        temporary.persist_noclobber(path).map(|_| ())
    };
    persisted.map_err(|error| format!("Could not replace startup settings: {}", error.error))?;
    Ok(())
}
