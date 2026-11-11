#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::fs;
#[cfg(target_os = "macos")]
use std::io::{self, Read};
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const MAX_APPLICATION_SCAN_TIME: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
const MAX_APPLICATION_SCAN_ENTRIES: usize = 200_000;
#[cfg(target_os = "macos")]
const MAX_APPLICATIONS: usize = 1_000;
#[cfg(target_os = "macos")]
const MAX_PLIST_BYTES: u64 = 1_000_000;
#[cfg(target_os = "macos")]
const MAX_PLIST_JSON_BYTES: usize = 8_000_000;
#[cfg(target_os = "macos")]
const APP_INFO_COMMAND_TIMEOUT: Duration = Duration::from_secs(1);
#[cfg(target_os = "macos")]
const MAX_PORT_ARGUMENTS: usize = 100;
#[cfg(target_os = "macos")]
const MAX_COMMAND_OUTPUT_BYTES: usize = 8_000_000;
#[cfg(target_os = "macos")]
const PORT_COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub source: &'static str,
    pub location: String,
    pub bundle_identifier: Option<String>,
    pub build_version: Option<String>,
    pub sparkle_feed_url: Option<String>,
    pub sparkle_public_key: Option<String>,
    pub has_app_store_receipt: bool,
    pub port_name: Option<String>,
}

pub struct ScanReport {
    pub applications: Vec<InstalledApp>,
    pub skipped: usize,
}

impl InstalledApp {
    pub fn collection_key(&self) -> Option<&str> {
        self.bundle_identifier
            .as_deref()
            .filter(|key| !key.is_empty())
            .or_else(|| (!self.location.is_empty()).then_some(self.location.as_str()))
    }
}

pub fn scan() -> ScanReport {
    let mut report = platform_scan();
    report
        .applications
        .sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    report
}

#[cfg(target_os = "macos")]
struct AppBundleMetadata {
    path: PathBuf,
    name: String,
    version: String,
    bundle_identifier: Option<String>,
    build_version: Option<String>,
    sparkle_feed_url: Option<String>,
    sparkle_public_key: Option<String>,
    has_app_store_receipt: bool,
}

#[cfg(target_os = "macos")]
fn platform_scan() -> ScanReport {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    let started = Instant::now();
    let mut skipped = 0;
    let mut visited = 0;
    let mut directories = Vec::new();
    for root in roots {
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                match root.canonicalize() {
                    Ok(path) => directories.push(path),
                    Err(_) => skipped += 1,
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => skipped += 1,
        }
    }

    let mut bundles = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    'walk: while let Some(directory) = directories.pop() {
        if started.elapsed() >= MAX_APPLICATION_SCAN_TIME {
            skipped += 1;
            break;
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        for entry in entries {
            if started.elapsed() >= MAX_APPLICATION_SCAN_TIME
                || visited >= MAX_APPLICATION_SCAN_ENTRIES
                || bundles.len() >= MAX_APPLICATIONS
            {
                skipped += 1;
                break 'walk;
            }
            visited += 1;
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                skipped += 1;
                continue;
            };
            if kind.is_symlink() || !kind.is_dir() {
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) == Some("app") {
                match path.canonicalize() {
                    Ok(canonical) if canonical.starts_with(&directory) => {
                        if seen.insert(canonical.clone()) {
                            bundles.push(canonical);
                        }
                    }
                    _ => skipped += 1,
                }
            } else if !crate::macos_orphans::is_package(&path) {
                directories.push(path);
            }
        }
    }

    let mut metadata = Vec::with_capacity(bundles.len());
    for path in bundles {
        if started.elapsed() >= MAX_APPLICATION_SCAN_TIME {
            skipped += 1;
            break;
        }
        let info = match read_bundle_info(&path, started) {
            Ok(info) => info,
            Err(_) => {
                skipped += 1;
                serde_json::Value::Null
            }
        };
        let string_value = |key: &str| {
            info.get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let bundle_identifier = string_value("CFBundleIdentifier")
            .filter(|value| crate::macos_orphans::is_bundle_identifier(value));
        let name = string_value("CFBundleDisplayName")
            .or_else(|| string_value("CFBundleName"))
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        let build_version = string_value("CFBundleVersion");
        let version = string_value("CFBundleShortVersionString")
            .or_else(|| build_version.clone())
            .unwrap_or_default();
        let receipt = path.join("Contents/_MASReceipt/receipt");
        let has_app_store_receipt = fs::symlink_metadata(receipt)
            .map(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
            .unwrap_or(false);
        metadata.push(AppBundleMetadata {
            path,
            name,
            version,
            bundle_identifier,
            build_version,
            sparkle_feed_url: string_value("SUFeedURL"),
            sparkle_public_key: string_value("SUPublicEDKey"),
            has_app_store_receipt,
        });
    }

    let port_owners = resolve_port_owners(&metadata, started, &mut skipped);
    let applications = metadata
        .into_iter()
        .map(|app| {
            let info_path = app.path.join("Contents/Info.plist");
            let port_name = port_owners.get(&info_path).cloned();
            InstalledApp {
                name: app.name,
                version: app.version,
                source: if port_name.is_some() {
                    "MacPorts application"
                } else {
                    "Application bundle"
                },
                location: app.path.to_string_lossy().into_owned(),
                bundle_identifier: app.bundle_identifier,
                build_version: app.build_version,
                sparkle_feed_url: app.sparkle_feed_url,
                sparkle_public_key: app.sparkle_public_key,
                has_app_store_receipt: app.has_app_store_receipt,
                port_name,
            }
        })
        .collect();
    ScanReport {
        applications,
        skipped,
    }
}

#[cfg(target_os = "macos")]
fn resolve_port_owners(
    applications: &[AppBundleMetadata],
    started: Instant,
    skipped: &mut usize,
) -> std::collections::BTreeMap<PathBuf, String> {
    let Some(port) = crate::platform::macports_executable() else {
        return std::collections::BTreeMap::new();
    };
    let paths = applications
        .iter()
        .map(|app| app.path.join("Contents/Info.plist"))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut owners = std::collections::BTreeMap::new();
    for batch in paths.chunks(MAX_PORT_ARGUMENTS) {
        if started.elapsed() >= MAX_APPLICATION_SCAN_TIME {
            *skipped += batch.len();
            break;
        }
        let mut command = Command::new(&port);
        command.arg("provides").args(batch);
        let output = match run_bounded_command(
            &mut command,
            PORT_COMMAND_TIMEOUT.min(MAX_APPLICATION_SCAN_TIME.saturating_sub(started.elapsed())),
            MAX_COMMAND_OUTPUT_BYTES,
        ) {
            Ok(output) if output.status.success() && !output.truncated => output,
            _ => {
                *skipped += batch.len();
                continue;
            }
        };
        let text = String::from_utf8_lossy(&output.stdout);
        for path in batch {
            let prefix = format!("{} is provided by: ", path.display());
            if let Some(owner) = text
                .lines()
                .find_map(|line| line.strip_prefix(&prefix))
                .map(str::trim)
                .filter(|owner| !owner.is_empty())
            {
                owners.insert(path.clone(), owner.to_owned());
            }
        }
    }
    owners
}

#[cfg(target_os = "macos")]
pub(super) struct BoundedOutput {
    pub(super) status: ExitStatus,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) truncated: bool,
}

#[cfg(target_os = "macos")]
fn read_bundle_info(
    application: &std::path::Path,
    started: Instant,
) -> Result<serde_json::Value, String> {
    let info = application.join("Contents/Info.plist");
    let metadata = fs::symlink_metadata(&info)
        .map_err(|error| format!("Could not inspect application Info.plist: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_PLIST_BYTES
    {
        return Err("Application Info.plist is not a bounded regular file.".to_owned());
    }
    let timeout =
        APP_INFO_COMMAND_TIMEOUT.min(MAX_APPLICATION_SCAN_TIME.saturating_sub(started.elapsed()));
    if timeout.is_zero() {
        return Err("Application scan time limit was reached.".to_owned());
    }
    let mut command = Command::new("/usr/bin/plutil");
    command.args(["-convert", "json", "-o", "-"]).arg(&info);
    let output = run_bounded_command(&mut command, timeout, MAX_PLIST_JSON_BYTES)?;
    if !output.status.success() || output.truncated {
        return Err("Application Info.plist could not be converted to bounded JSON.".to_owned());
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Application Info.plist JSON is invalid: {error}"))
}

#[cfg(target_os = "macos")]
pub(super) fn run_bounded_command(
    command: &mut Command,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<BoundedOutput, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start {program}: {error}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{program} output was unavailable."));
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{program} diagnostics were unavailable."));
    };
    let stdout_reader = std::thread::spawn(move || read_capped(stdout, max_output_bytes));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr, max_output_bytes));
    let waited = wait_for_child(&mut child, timeout);
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("{program} output reader stopped unexpectedly."))?
        .map_err(|error| format!("Could not read {program} output: {error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("{program} diagnostic reader stopped unexpectedly."))?
        .map_err(|error| format!("Could not read {program} diagnostics: {error}"))?;
    let (status, timed_out) =
        waited.map_err(|error| format!("Could not wait for {program}: {error}"))?;
    if timed_out || stderr.1 {
        return Err(format!(
            "{program} timed out or returned too much diagnostic data."
        ));
    }
    Ok(BoundedOutput {
        status,
        stdout: stdout.0,
        stderr: stderr.0,
        truncated: stdout.1,
    })
}

#[cfg(target_os = "macos")]
fn wait_for_child(child: &mut Child, timeout: Duration) -> io::Result<(ExitStatus, bool)> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Ok(None) => {
                let _ = child.kill();
                return child.wait().map(|status| (status, true));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn read_capped(mut reader: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(limit.min(16 * 1024));
    let mut truncated = false;
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
        truncated |= count > remaining;
    }
    Ok((output, truncated))
}

#[cfg(target_os = "linux")]
fn platform_scan() -> ScanReport {
    let mut roots = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let mut found = Vec::new();
    for root in roots {
        for path in directory_entries(&root) {
            if path.extension().and_then(|extension| extension.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(name) = contents
                .lines()
                .find_map(|line| line.strip_prefix("Name="))
                .filter(|name| !name.is_empty())
            {
                found.push(InstalledApp {
                    name: name.to_owned(),
                    version: String::new(),
                    source: "Desktop entry",
                    location: path.to_string_lossy().into_owned(),
                    bundle_identifier: None,
                    build_version: None,
                    sparkle_feed_url: None,
                    sparkle_public_key: None,
                    has_app_store_receipt: false,
                    port_name: None,
                });
            }
        }
    }
    ScanReport {
        applications: found,
        skipped: 0,
    }
}

#[cfg(windows)]
fn platform_scan() -> ScanReport {
    use app_core::installed_applications::InstalledApplicationsProvider;
    use app_platform_windows::WindowsInstalledApplications;
    let system_drive = format!(
        "{}\\",
        std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".to_owned())
            .trim_end_matches('\\')
    );
    let applications = WindowsInstalledApplications
        .collect(&system_drive, None)
        .applications
        .into_iter()
        .map(|app| InstalledApp {
            name: app.name,
            version: app.version,
            source: "Windows registry",
            location: app.install_location,
            bundle_identifier: None,
            build_version: None,
            sparkle_feed_url: None,
            sparkle_public_key: None,
            has_app_store_receipt: false,
            port_name: None,
        })
        .collect();
    ScanReport {
        applications,
        skipped: 0,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn platform_scan() -> ScanReport {
    ScanReport {
        applications: Vec::new(),
        skipped: 0,
    }
}

#[cfg(target_os = "linux")]
fn directory_entries(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}
