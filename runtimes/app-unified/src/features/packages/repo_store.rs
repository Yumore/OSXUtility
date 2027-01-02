use app_core::cancellation::CancellationToken;
use serde::Deserialize;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

const SEARCH_ENDPOINT: &str = "https://api.github-store.org/v1/search";
const GITHUB_API: &str = "https://api.github.com";
const MAX_SEARCH_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RELEASE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 1_500_000_000;
const MAX_DOWNLOAD_SECONDS: u64 = 300;
const MAX_PAYLOAD_ENTRIES: usize = 100_000;
const MAX_PAYLOAD_DEPTH: usize = 256;
const MAX_COMMAND_DIAGNOSTIC_BYTES: u64 = 1024 * 1024;
const MAX_CURL_METADATA_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug)]
pub struct RepositoryResult {
    pub full_name: String,
    pub description: Option<String>,
    pub stars: u64,
    pub release_url: String,
    pub latest_tag: Option<String>,
    pub has_macos_installer: bool,
}

#[derive(Clone, Debug)]
pub struct InstallPlan {
    pub repository: String,
    pub release_tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub size: u64,
    format: PackageFormat,
}

#[derive(Debug)]
pub enum InstallEvent {
    Progress {
        stage: String,
        completed: Option<u64>,
        total: Option<u64>,
        message: String,
    },
    Log(String),
    Finished(Result<String, String>),
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<SearchRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchRepository {
    full_name: String,
    description: Option<String>,
    #[serde(default)]
    stargazers_count: u64,
    releases_url: String,
    latest_release_tag: Option<String>,
    #[serde(default)]
    has_installers_macos: bool,
    platform_releases: Option<std::collections::HashMap<String, PlatformRelease>>,
}

#[derive(Deserialize)]
struct PlatformRelease {
    tag: String,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    state: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PackageFormat {
    Archive,
    DiskImage,
    Installer,
    InstallerBundle,
}

impl PackageFormat {
    fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if [
            ".tar.gz",
            ".tgz",
            ".tar.xz",
            ".txz",
            ".tar.bz2",
            ".tbz2",
            ".tbz",
            ".tar",
            ".zip",
            ".tar.lzma",
            ".tlz",
            ".tar.z",
            ".taz",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
        {
            Some(Self::Archive)
        } else if name.ends_with(".dmg") {
            Some(Self::DiskImage)
        } else if name.ends_with(".pkg") || name.ends_with(".mpkg") {
            Some(Self::Installer)
        } else {
            None
        }
    }

    fn extension(self, name: &str) -> &'static str {
        match self {
            Self::DiskImage => "dmg",
            Self::Installer => {
                if name.to_ascii_lowercase().ends_with(".mpkg") {
                    "mpkg"
                } else {
                    "pkg"
                }
            }
            Self::Archive => {
                if name.to_ascii_lowercase().ends_with(".zip") {
                    "zip"
                } else if name.to_ascii_lowercase().ends_with(".tar.xz")
                    || name.to_ascii_lowercase().ends_with(".txz")
                {
                    "tar.xz"
                } else if name.to_ascii_lowercase().ends_with(".tar.bz2")
                    || name.to_ascii_lowercase().ends_with(".tbz2")
                    || name.to_ascii_lowercase().ends_with(".tbz")
                {
                    "tar.bz2"
                } else if name.to_ascii_lowercase().ends_with(".tar.gz")
                    || name.to_ascii_lowercase().ends_with(".tgz")
                {
                    "tar.gz"
                } else if name.to_ascii_lowercase().ends_with(".tar.lzma") {
                    "tar.lzma"
                } else if name.to_ascii_lowercase().ends_with(".tlz") {
                    "tlz"
                } else if name.to_ascii_lowercase().ends_with(".tar.z") {
                    "tar.z"
                } else if name.to_ascii_lowercase().ends_with(".taz") {
                    "taz"
                } else {
                    "tar"
                }
            }
            Self::InstallerBundle => "app",
        }
    }

    fn label(self, name: &str) -> &'static str {
        match self {
            Self::Archive if name.to_ascii_lowercase().ends_with(".zip") => "ZIP archive",
            Self::Archive => "TAR archive",
            Self::DiskImage => "DMG disk image",
            Self::Installer if name.to_ascii_lowercase().ends_with(".mpkg") => "MPKG installer",
            Self::Installer => "PKG installer",
            Self::InstallerBundle => ".app application",
        }
    }
}

pub fn search(query: &str) -> Result<Vec<RepositoryResult>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut url = Url::parse(SEARCH_ENDPOINT).map_err(|error| error.to_string())?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("platform", "macos")
        .append_pair("limit", "40");
    let workspace = tempfile::Builder::new()
        .prefix("osxutility-repo-search-")
        .tempdir()
        .map_err(|error| format!("Could not create a temporary search workspace: {error}"))?;
    let output = workspace.path().join("search.json");
    curl_to_file(
        &url,
        &output,
        MAX_SEARCH_BYTES,
        Duration::from_secs(40),
        None,
        None,
    )?;
    let metadata = fs::metadata(&output)
        .map_err(|error| format!("Could not inspect search response: {error}"))?;
    if metadata.len() > MAX_SEARCH_BYTES {
        return Err("Repo Store search response exceeded its size limit.".to_owned());
    }
    let bytes =
        fs::read(&output).map_err(|error| format!("Could not read search response: {error}"))?;
    let response: SearchResponse = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Repo Store returned invalid search data: {error}"))?;
    Ok(response
        .items
        .into_iter()
        .filter(|item| item.has_installers_macos)
        .take(40)
        .map(|item| RepositoryResult {
            full_name: item.full_name,
            description: item.description,
            stars: item.stargazers_count,
            release_url: item.releases_url,
            latest_tag: item
                .platform_releases
                .and_then(|releases| releases.get("macos").map(|release| release.tag.clone()))
                .or(item.latest_release_tag),
            has_macos_installer: item.has_installers_macos,
        })
        .collect())
}

#[cfg(target_os = "macos")]
pub fn prepare_install(repository: &str) -> Result<InstallPlan, String> {
    let (owner, name) = repository_parts(repository)?;
    let mut url = Url::parse(GITHUB_API).map_err(|error| error.to_string())?;
    url.path_segments_mut()
        .map_err(|_| "Could not construct the GitHub release URL.".to_owned())?
        .extend(["repos", &owner, &name, "releases", "latest"]);
    let workspace = tempfile::Builder::new()
        .prefix("osxutility-repo-release-")
        .tempdir()
        .map_err(|error| format!("Could not create a release lookup workspace: {error}"))?;
    let output = workspace.path().join("release.json");
    curl_to_file(
        &url,
        &output,
        MAX_RELEASE_BYTES,
        Duration::from_secs(40),
        None,
        None,
    )?;
    let metadata = fs::metadata(&output)
        .map_err(|error| format!("Could not inspect release data: {error}"))?;
    if metadata.len() > MAX_RELEASE_BYTES {
        return Err("GitHub Release metadata exceeded its size limit.".to_owned());
    }
    let bytes = fs::read(&output)
        .map_err(|error| format!("Could not read GitHub Release data: {error}"))?;
    let release: GitHubRelease = serde_json::from_slice(&bytes)
        .map_err(|error| format!("GitHub returned invalid release data: {error}"))?;
    let asset = select_asset(&release.assets)?;
    Ok(InstallPlan {
        repository: repository.to_owned(),
        release_tag: release.tag_name.unwrap_or_else(|| "latest".to_owned()),
        asset_name: asset.name,
        download_url: asset.browser_download_url,
        size: asset.size,
        format: asset.format,
    })
}

#[cfg(target_os = "macos")]
pub fn install(plan: &InstallPlan, cancel: CancellationToken, events: Sender<InstallEvent>) {
    let result = install_inner(plan, cancel.clone(), &events);
    let _ = events.send(InstallEvent::Finished(result));
}

#[cfg(target_os = "macos")]
fn install_inner(
    plan: &InstallPlan,
    cancel: CancellationToken,
    events: &Sender<InstallEvent>,
) -> Result<String, String> {
    if cancel.is_cancelled() {
        return Err("Installation cancelled.".to_owned());
    }
    let workspace = tempfile::Builder::new()
        .prefix("osxutility-repo-install-")
        .tempdir()
        .map_err(|error| format!("Could not create a private installation workspace: {error}"))?;
    let workspace_path = match workspace.path().canonicalize() {
        Ok(path) => path,
        Err(error) => {
            let message = format!("Could not verify the private installation workspace: {error}");
            return match workspace.close() {
                Ok(()) => Err(message),
                Err(cleanup_error) => Err(format!(
                    "{message}\nTemporary installation files could not be fully removed: {cleanup_error}"
                )),
            };
        }
    };
    let result = (|| {
        let archive = workspace_path.join(format!(
            "release.{}",
            plan.format.extension(&plan.asset_name)
        ));
        let _ = events.send(InstallEvent::Log(format!(
            "Downloading {} from {} ({})",
            plan.asset_name,
            plan.repository,
            byte_description(plan.size)
        )));
        let download_url = Url::parse(&plan.download_url)
            .map_err(|_| "The GitHub asset URL is invalid.".to_owned())?;
        validate_github_asset_url(&download_url)?;
        curl_to_file(
            &download_url,
            &archive,
            MAX_PACKAGE_BYTES,
            Duration::from_secs(MAX_DOWNLOAD_SECONDS),
            Some((plan.size, cancel.clone(), events.clone())),
            Some(events.clone()),
        )?;
        if fs::metadata(&archive)
            .map_err(|error| format!("Could not inspect downloaded package: {error}"))?
            .len()
            != plan.size
        {
            return Err(
                "The downloaded package size did not match the GitHub release metadata.".to_owned(),
            );
        }
        if cancel.is_cancelled() {
            return Err("Installation cancelled.".to_owned());
        }
        let _ = events.send(InstallEvent::Log(format!(
            "Download complete. Inspecting {} payload.",
            plan.format.label(&plan.asset_name)
        )));
        let warnings = install_payload(
            &archive,
            plan.format,
            &workspace_path,
            cancel,
            events.clone(),
            0,
        )?;
        let _ = events.send(InstallEvent::Progress {
            stage: "Complete".to_owned(),
            completed: Some(1),
            total: Some(1),
            message: plan.repository.clone(),
        });
        let warning_text = if warnings.is_empty() {
            String::new()
        } else {
            format!("\n{}", warnings.join("\n"))
        };
        Ok(format!(
            "Installed {} from {}.{}",
            plan.asset_name, plan.repository, warning_text
        ))
    })();

    match workspace.close() {
        Ok(()) => {
            let _ = events.send(InstallEvent::Log(
                "Temporary installation workspace removed.".to_owned(),
            ));
            result
        }
        Err(cleanup_error) => {
            let _ = events.send(InstallEvent::Log(format!(
                "Temporary installation workspace cleanup failed: {cleanup_error}"
            )));
            match result {
                Ok(message) => Ok(format!(
                    "{message}\nInstallation completed, but temporary files could not be fully removed: {cleanup_error}"
                )),
                Err(error) => Err(format!(
                    "{error}\nTemporary installation files could not be fully removed: {cleanup_error}"
                )),
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn install_payload(
    source: &Path,
    format: PackageFormat,
    workspace: &Path,
    cancel: CancellationToken,
    events: Sender<InstallEvent>,
    depth: usize,
) -> Result<Vec<String>, String> {
    if depth > 2 {
        return Err("The package contains too many nested installer layers.".to_owned());
    }
    if cancel.is_cancelled() {
        return Err("Installation cancelled.".to_owned());
    }
    match format {
        PackageFormat::Archive => {
            let archive_source = prepare_tar_source(source, workspace, &cancel, &events)?;
            let archive_path = path_string(&archive_source)?;
            let mut preview = crate::archives::preview_with_cancel_and_password(
                &archive_path,
                Some(&cancel),
                &[],
            )?;
            if preview.requires_password {
                return Err(
                    "Encrypted release archives are not supported for automatic installation."
                        .to_owned(),
                );
            }
            let extraction = workspace.join(format!("extracted-{depth}"));
            if fs::symlink_metadata(&extraction).is_ok() {
                return Err(
                    "A temporary extraction folder already exists; installation stopped."
                        .to_owned(),
                );
            }
            preview.output_dir = extraction.clone();
            let progress = std::sync::Arc::new(std::sync::Mutex::new(
                crate::archives::TaskProgress::default(),
            ));
            let reporter_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let reporter_progress = std::sync::Arc::clone(&progress);
            let reporter_stop_flag = std::sync::Arc::clone(&reporter_stop);
            let reporter_events = events.clone();
            let reporter = thread::spawn(move || {
                let mut last = None;
                while !reporter_stop_flag.load(std::sync::atomic::Ordering::Acquire) {
                    let snapshot = reporter_progress
                        .lock()
                        .map(|progress| (progress.fraction, progress.message.clone()))
                        .unwrap_or((None, String::new()));
                    if last.as_ref() != Some(&snapshot) {
                        let _ = reporter_events.send(InstallEvent::Progress {
                            stage: "Extracting release archive".to_owned(),
                            completed: snapshot.0.map(|value| (value * 100.0) as u64),
                            total: Some(100),
                            message: snapshot.1.clone(),
                        });
                        last = Some(snapshot);
                    }
                    thread::sleep(Duration::from_millis(150));
                }
            });
            let result = crate::archives::extract_with_password_progress(
                &preview,
                cancel.clone(),
                std::sync::Arc::clone(&progress),
                "",
            );
            reporter_stop.store(true, std::sync::atomic::Ordering::Release);
            let _ = reporter.join();
            if result.is_err() && cancel.is_cancelled() {
                return Err("Installation cancelled.".to_owned());
            }
            result.map_err(|_| "The release archive could not be safely extracted.".to_owned())?;
            let payload = find_installable_payload(&extraction, &cancel)?;
            install_payload(
                &payload.path,
                payload.format,
                workspace,
                cancel,
                events,
                depth + 1,
            )
        }
        PackageFormat::DiskImage => install_disk_image(source, workspace, cancel, events, depth),
        PackageFormat::Installer => {
            if cancel.is_cancelled() {
                return Err("Installation cancelled.".to_owned());
            }
            let _ = events.send(InstallEvent::Log(
                "Requesting administrator authorization for the macOS installer.".to_owned(),
            ));
            let _ = events.send(InstallEvent::Progress {
                stage: "Waiting for administrator authorization".to_owned(),
                completed: None,
                total: None,
                message: String::new(),
            });
            let command = format!(
                "/usr/sbin/installer -pkg {} -target /",
                shell_quote(&source.to_string_lossy())
            );
            crate::startup_macos::run_authorized_shell(&command)?;
            Ok(Vec::new())
        }
        PackageFormat::InstallerBundle => {
            let _ = events.send(InstallEvent::Log(
                "Validating the application bundle identity.".to_owned(),
            ));
            let _ = events.send(InstallEvent::Progress {
                stage: "Waiting for administrator authorization".to_owned(),
                completed: None,
                total: None,
                message: String::new(),
            });
            install_application_bundle(source, cancel)?;
            Ok(Vec::new())
        }
    }
}

#[cfg(target_os = "macos")]
fn prepare_tar_source(
    source: &Path,
    workspace: &Path,
    cancel: &CancellationToken,
    events: &Sender<InstallEvent>,
) -> Result<PathBuf, String> {
    let filename = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !filename.ends_with(".tar.z") && !filename.ends_with(".taz") {
        return Ok(source.to_path_buf());
    }
    let executable =
        crate::platform::find_executable("uncompress", &["/usr/bin/uncompress", "/bin/uncompress"])
            .ok_or_else(|| {
                "This macOS system has no uncompress utility for .tar.Z releases.".to_owned()
            })?;
    let destination = workspace.join("decompressed-release.tar");
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(
            "A temporary decompression file already exists; installation stopped.".to_owned(),
        );
    }
    let _ = events.send(InstallEvent::Log(
        "Decompressing the legacy Unix-compress TAR payload.".to_owned(),
    ));
    let mut child = Command::new(executable)
        .arg("-c")
        .arg(source)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start the uncompress utility: {error}"))?;
    let result = (|| {
        let mut stdout = child.stdout.take().ok_or_else(|| {
            "The uncompress utility did not provide its output stream.".to_owned()
        })?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|error| format!("Could not create a temporary TAR file: {error}"))?;
        let mut buffer = [0_u8; 64 * 1024];
        let mut total = 0_u64;
        loop {
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Installation cancelled.".to_owned());
            }
            let read = stdout
                .read(&mut buffer)
                .map_err(|error| format!("Could not decompress the TAR payload: {error}"))?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > 8_000_000_000 {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The decompressed TAR payload exceeded its 8 GB limit.".to_owned());
            }
            output.write_all(&buffer[..read]).map_err(|error| {
                format!("Could not write the decompressed TAR payload: {error}")
            })?;
        }
        output
            .sync_all()
            .map_err(|error| format!("Could not sync the decompressed TAR payload: {error}"))?;
        drop(stdout);
        let status = child
            .wait()
            .map_err(|error| format!("Could not wait for the uncompress utility: {error}"))?;
        if !status.success() {
            return Err(format!("The uncompress utility exited with {status}."));
        }
        Ok(destination.clone())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_file(&destination);
    }
    result
}

#[cfg(target_os = "macos")]
fn install_disk_image(
    disk_image: &Path,
    workspace: &Path,
    cancel: CancellationToken,
    events: Sender<InstallEvent>,
    depth: usize,
) -> Result<Vec<String>, String> {
    let mount = workspace.join(format!("mounted-{depth}"));
    fs::create_dir(&mount)
        .map_err(|error| format!("Could not create the DMG mount folder: {error}"))?;
    let disk_image_path = path_string(disk_image)?;
    let mount_path = path_string(&mount)?;
    let _ = events.send(InstallEvent::Progress {
        stage: "Mounting release disk image".to_owned(),
        completed: None,
        total: None,
        message: String::new(),
    });
    if let Err(error) = run_command(
        "/usr/bin/hdiutil",
        &[
            "attach",
            &disk_image_path,
            "-nobrowse",
            "-readonly",
            "-mountpoint",
            &mount_path,
        ],
        &cancel,
        Duration::from_secs(300),
    ) {
        let detach = run_command(
            "/usr/bin/hdiutil",
            &["detach", &mount_path, "-quiet"],
            &CancellationToken::default(),
            Duration::from_secs(30),
        );
        return Err(match detach {
            Ok(()) => error,
            Err(detach_error) => {
                format!("{error}; cleanup detach also failed: {detach_error}")
            }
        });
    }
    let result = (|| {
        let payload = find_installable_payload(&mount, &cancel)?;
        install_payload(
            &payload.path,
            payload.format,
            workspace,
            cancel,
            events,
            depth + 1,
        )
    })();
    let detach = run_command(
        "/usr/bin/hdiutil",
        &["detach", &mount_path, "-quiet"],
        &CancellationToken::default(),
        Duration::from_secs(30),
    );
    match (result, detach) {
        (Ok(warnings), Ok(())) => Ok(warnings),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(detach_error)) => Err(format!(
            "{error}; mounted disk image cleanup failed: {detach_error}"
        )),
        (Ok(mut warnings), Err(error)) => {
            warnings.push(format!(
                "Application installed, but the DMG could not be detached: {error}"
            ));
            Ok(warnings)
        }
    }
}

#[cfg(target_os = "macos")]
struct InstallablePayload {
    path: PathBuf,
    format: PackageFormat,
}

#[cfg(target_os = "macos")]
fn find_installable_payload(
    root: &Path,
    cancel: &CancellationToken,
) -> Result<InstallablePayload, String> {
    let mut apps = Vec::new();
    let mut packages = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut visited = 0_usize;
    while let Some((directory, depth)) = stack.pop() {
        if cancel.is_cancelled() {
            return Err("Installation cancelled.".to_owned());
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("Could not inspect installer contents: {error}"))?;
        for entry in entries {
            if cancel.is_cancelled() {
                return Err("Installation cancelled.".to_owned());
            }
            visited = visited.saturating_add(1);
            if visited > MAX_PAYLOAD_ENTRIES {
                return Err("The installer contains too many files to inspect safely.".to_owned());
            }
            let entry =
                entry.map_err(|error| format!("Could not read installer entry: {error}"))?;
            let path = entry.path();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("Could not inspect installer entry: {error}"))?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                if path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
                {
                    apps.push(path);
                    continue;
                } else if path.extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("pkg") || extension.eq_ignore_ascii_case("mpkg")
                }) {
                    packages.push(InstallablePayload {
                        path,
                        format: PackageFormat::Installer,
                    });
                    continue;
                } else {
                    if depth >= MAX_PAYLOAD_DEPTH {
                        return Err(
                            "The installer directory tree is nested too deeply to inspect safely."
                                .to_owned(),
                        );
                    }
                    stack.push((path, depth + 1));
                }
            } else if metadata.is_file() {
                let extension = path
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or_default();
                let lower = extension.to_ascii_lowercase();
                if matches!(lower.as_str(), "pkg" | "mpkg") {
                    packages.push(InstallablePayload {
                        path,
                        format: PackageFormat::Installer,
                    });
                } else if lower == "dmg" {
                    packages.push(InstallablePayload {
                        path,
                        format: PackageFormat::DiskImage,
                    });
                }
            }
        }
    }
    if apps.len() == 1 {
        return Ok(InstallablePayload {
            path: apps.remove(0),
            format: PackageFormat::InstallerBundle,
        });
    }
    if apps.len() > 1 {
        return Err(
            "The release archive contains multiple applications; installation stopped.".to_owned(),
        );
    }
    match packages.len() {
        1 => Ok(packages.remove(0)),
        0 => Err("No .app, .dmg, .pkg, or .mpkg installer was found in the release.".to_owned()),
        _ => Err(
            "The release archive contains multiple installers; installation stopped.".to_owned(),
        ),
    }
}

#[cfg(target_os = "macos")]
fn install_application_bundle(path: &Path, cancel: CancellationToken) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect the application bundle: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("The release application bundle is not a real directory.".to_owned());
    }
    let app_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.to_ascii_lowercase().ends_with(".app") && *name != ".app")
        .ok_or_else(|| "The application bundle has an invalid name.".to_owned())?;
    let contents = path.join("Contents");
    let contents_metadata = fs::symlink_metadata(&contents)
        .map_err(|error| format!("The application bundle has no Contents directory: {error}"))?;
    if !contents_metadata.is_dir() || contents_metadata.file_type().is_symlink() {
        return Err("The application bundle has an invalid Contents directory.".to_owned());
    }
    let info = path.join("Contents/Info.plist");
    let info_metadata = fs::symlink_metadata(&info)
        .map_err(|error| format!("The application bundle has no readable Info.plist: {error}"))?;
    if !info_metadata.is_file() || info_metadata.file_type().is_symlink() {
        return Err("The application bundle has an invalid Info.plist.".to_owned());
    }
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&info)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not validate the application's Bundle ID: {error}"))?;
    let mut identifier_bytes = Vec::with_capacity(256);
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not read the application's Bundle ID.".to_owned())?;
    stdout
        .take(257)
        .read_to_end(&mut identifier_bytes)
        .map_err(|error| format!("Could not read the application's Bundle ID: {error}"))?;
    if identifier_bytes.len() > 256 {
        let _ = child.kill();
        let _ = child.wait();
        return Err("The application Bundle ID exceeds its size limit.".to_owned());
    }
    let status = child
        .wait()
        .map_err(|error| format!("Could not validate the application's Bundle ID: {error}"))?;
    let identifier = String::from_utf8_lossy(&identifier_bytes).trim().to_owned();
    if !status.success()
        || identifier.is_empty()
        || identifier.len() > 255
        || identifier.chars().any(char::is_control)
    {
        return Err("The application bundle has no valid Bundle ID.".to_owned());
    }
    if cancel.is_cancelled() {
        return Err("Installation cancelled.".to_owned());
    }
    let destination = Path::new("/Applications").join(app_name);
    let staging =
        Path::new("/Applications").join(format!(".{app_name}.installing-{}", uuid_token()?));
    let command = format!(
        "/usr/bin/test ! -e {destination} && /usr/bin/test ! -L {destination} || {{ echo 'Target application already exists; existing app was not replaced'; exit 73; }}; \
         /bin/mkdir -m 700 {staging} || exit 73; \
         /usr/bin/ditto {source} {staging} || {{ /bin/rm -rf {staging}; exit 1; }}; \
         /bin/mv -n {staging} {destination} || {{ /bin/rm -rf {staging}; exit 1; }}; \
         if /usr/bin/test -e {staging} || /usr/bin/test -L {staging}; then /bin/rm -rf {staging}; echo 'Target application appeared during installation; existing app was not replaced'; exit 73; fi",
        destination = shell_quote(&path_string(&destination)?),
        source = shell_quote(&path_string(path)?),
        staging = shell_quote(&path_string(&staging)?),
    );
    crate::startup_macos::run_authorized_shell(&command)
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetArchitecture {
    Arm64,
    X86_64,
}

#[cfg(target_os = "macos")]
fn select_asset(assets: &[GitHubAsset]) -> Result<InstallPlanAsset, String> {
    let architecture = current_architecture();
    let mut candidates = assets
        .iter()
        .filter_map(|asset| {
            if asset.state != "uploaded" || asset.size == 0 || asset.size > MAX_PACKAGE_BYTES {
                return None;
            }
            let format = PackageFormat::from_name(&asset.name)?;
            let url = Url::parse(&asset.browser_download_url).ok()?;
            if validate_github_asset_url(&url).is_err() {
                return None;
            }
            let name = asset.name.to_ascii_lowercase();
            let tokens = name
                .split(|character: char| !character.is_ascii_alphanumeric())
                .collect::<Vec<_>>();
            let excluded = [
                "windows", "win32", "win64", "linux", "freebsd", "source", "sources", "checksum",
                "sha256", "sha512", "asc", "sig",
            ];
            if excluded.iter().any(|token| tokens.contains(token)) {
                return None;
            }
            let platform = ["macos", "mac-os", "mac_os", "darwin", "osx", "mac"]
                .iter()
                .any(|term| name.contains(term));
            let arm = ["arm64", "aarch64", "apple-silicon", "apple_silicon"]
                .iter()
                .any(|term| name.contains(term));
            let intel = ["x86_64", "x64", "intel", "amd64"]
                .iter()
                .any(|term| name.contains(term));
            if (architecture == AssetArchitecture::Arm64
                && intel
                && !arm
                && !name.contains("universal"))
                || (architecture == AssetArchitecture::X86_64
                    && arm
                    && !intel
                    && !name.contains("universal"))
            {
                return None;
            }
            let score = i32::from(platform) * 4
                + if name.contains("universal") {
                    3
                } else if (architecture == AssetArchitecture::Arm64 && arm)
                    || (architecture == AssetArchitecture::X86_64 && intel)
                {
                    5
                } else {
                    0
                }
                + i32::from(format == PackageFormat::Installer);
            Some((asset, format, score))
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        left.2.cmp(&right.2).then_with(|| {
            right
                .0
                .name
                .to_ascii_lowercase()
                .cmp(&left.0.name.to_ascii_lowercase())
        })
    });
    let (asset, format, _) = candidates.pop().ok_or_else(|| {
        "The latest GitHub release has no supported macOS installer asset.".to_owned()
    })?;
    Ok(InstallPlanAsset {
        name: asset.name.clone(),
        browser_download_url: asset.browser_download_url.clone(),
        size: asset.size,
        format,
    })
}

#[cfg(target_os = "macos")]
struct InstallPlanAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    format: PackageFormat,
}

#[cfg(target_os = "macos")]
fn current_architecture() -> AssetArchitecture {
    #[cfg(target_arch = "aarch64")]
    {
        AssetArchitecture::Arm64
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        AssetArchitecture::X86_64
    }
}

fn repository_parts(repository: &str) -> Result<(String, String), String> {
    let parts = repository.split('/').collect::<Vec<_>>();
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    };
    if parts.len() != 2 || !valid(parts[0]) || !valid(parts[1]) {
        return Err("The Repo Store repository identifier is invalid.".to_owned());
    }
    Ok((parts[0].to_owned(), parts[1].to_owned()))
}

fn validate_github_asset_url(url: &Url) -> Result<(), String> {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str() != Some("github.com")
        || url.port_or_known_default() != Some(443)
    {
        return Err("The package download URL is not a trusted GitHub HTTPS URL.".to_owned());
    }
    Ok(())
}

fn curl_to_file(
    url: &Url,
    destination: &Path,
    max_bytes: u64,
    timeout: Duration,
    progress: Option<(u64, CancellationToken, Sender<InstallEvent>)>,
    events: Option<Sender<InstallEvent>>,
) -> Result<(), String> {
    let curl = crate::platform::curl_executable()
        .ok_or_else(|| "curl is unavailable on this system.".to_owned())?;
    let mut command = Command::new(curl);
    command.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "3",
        "--connect-timeout",
        "15",
        "--max-time",
        &timeout.as_secs().to_string(),
        "--max-filesize",
        &max_bytes.to_string(),
        "--output",
    ]);
    command
        .arg(destination)
        .arg("--write-out")
        .arg("%{http_code}\n%{url_effective}")
        .arg(url.as_str());
    if url.host_str() == Some("api.github.com") {
        command.args([
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "User-Agent: OSXUtility",
        ]);
    } else {
        command.args([
            "--header",
            "Accept: application/json",
            "--header",
            "User-Agent: OSXUtility",
        ]);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start the HTTPS download: {error}"))?;
    let started = Instant::now();
    let mut last_percent = None;
    loop {
        let size = fs::metadata(destination)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if size > max_bytes {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The response exceeded its configured size limit.".to_owned());
        }
        if let Some((expected, cancel, sender)) = &progress {
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Installation cancelled.".to_owned());
            }
            if size > *expected {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The release asset exceeded its declared or allowed size.".to_owned());
            }
            let percent = ((size.saturating_mul(100) / (*expected).max(1)).min(100)) as u8;
            if last_percent != Some(percent) {
                let _ = sender.send(InstallEvent::Progress {
                    stage: "Downloading release package".to_owned(),
                    completed: Some(size),
                    total: Some(*expected),
                    message: format!("{percent}%"),
                });
                last_percent = Some(percent);
            }
        }
        if started.elapsed() > timeout + Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The network request exceeded its time limit.".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(format!(
                        "The HTTPS request failed with curl status {status}."
                    ));
                }
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not check the HTTPS request: {error}"));
            }
        }
    }
    let mut stdout = Vec::new();
    if let Some(pipe) = child.stdout.take() {
        pipe.take(MAX_CURL_METADATA_BYTES + 1)
            .read_to_end(&mut stdout)
            .map_err(|error| format!("Could not read the HTTPS response metadata: {error}"))?;
    }
    if stdout.len() as u64 > MAX_CURL_METADATA_BYTES {
        return Err("The HTTPS response metadata exceeded its size limit.".to_owned());
    }
    let output = String::from_utf8_lossy(&stdout);
    let mut lines = output.lines();
    let status = lines.next().unwrap_or_default().parse::<u16>().unwrap_or(0);
    let final_url = lines.next().unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(format!("The source returned HTTP {status}."));
    }
    let final_url =
        Url::parse(final_url).map_err(|_| "The HTTPS redirect URL is invalid.".to_owned())?;
    let final_host = final_url.host_str().unwrap_or_default();
    let same_host = final_host == url.host_str().unwrap_or_default();
    let github_asset_host = matches!(
        final_host,
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    );
    if final_url.scheme() != "https"
        || final_url.port_or_known_default() != Some(443)
        || (!same_host && !github_asset_host)
    {
        return Err("The download redirected to an untrusted host.".to_owned());
    }
    let size = fs::metadata(destination)
        .map_err(|error| format!("Could not inspect the downloaded response: {error}"))?
        .len();
    if size > max_bytes {
        return Err("The response exceeded its configured size limit.".to_owned());
    }
    if let Some((expected, _, sender)) = progress {
        let _ = sender.send(InstallEvent::Progress {
            stage: "Download complete".to_owned(),
            completed: Some(size),
            total: Some(expected),
            message: byte_description(size),
        });
    }
    if let Some(sender) = events {
        let _ = sender.send(InstallEvent::Log("HTTPS response received.".to_owned()));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn run_command(
    executable: &str,
    arguments: &[&str],
    cancel: &CancellationToken,
    timeout: Duration,
) -> Result<(), String> {
    let output = tempfile::Builder::new()
        .prefix("osxutility-repo-command-")
        .tempfile()
        .map_err(|error| format!("Could not prepare {executable}: {error}"))?;
    let stdout = output
        .as_file()
        .try_clone()
        .map_err(|error| format!("Could not prepare {executable} output: {error}"))?;
    let stderr = output
        .as_file()
        .try_clone()
        .map_err(|error| format!("Could not prepare {executable} diagnostics: {error}"))?;
    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|error| format!("Could not run {executable}: {error}"))?;
    let started = Instant::now();
    let result = loop {
        if output
            .as_file()
            .metadata()
            .map(|metadata| metadata.len() > MAX_COMMAND_DIAGNOSTIC_BYTES)
            .unwrap_or(false)
        {
            let _ = child.kill();
            let _ = child.wait();
            break Err(format!("{executable} output exceeded its size limit."));
        }
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            break Err("Installation cancelled.".to_owned());
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break Err(format!("{executable} exceeded its time limit."));
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(status)) => break Err(format!("{executable} failed with {status}.")),
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("Could not check {executable}: {error}"));
            }
        }
    };
    let mut diagnostic_bytes = Vec::new();
    if let Ok(file) = output.reopen() {
        let _ = file
            .take(MAX_COMMAND_DIAGNOSTIC_BYTES)
            .read_to_end(&mut diagnostic_bytes);
    }
    let diagnostic = String::from_utf8_lossy(&diagnostic_bytes).trim().to_owned();
    result.map_err(|error| {
        if diagnostic.trim().is_empty() {
            error
        } else {
            format!("{error}: {}", diagnostic.trim())
        }
    })
}

#[cfg(target_os = "macos")]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn path_string(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .ok_or_else(|| "The package path cannot be represented as UTF-8.".to_owned())?;
    if value.chars().any(char::is_control) {
        return Err("The package path contains unsupported control characters.".to_owned());
    }
    Ok(value.to_owned())
}

fn byte_description(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(target_os = "macos")]
fn uuid_token() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("Could not generate a private temporary name: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
