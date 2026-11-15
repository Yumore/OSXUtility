use crate::applications::InstalledApp;
use crate::sparkle_installer::{self, InstallEvent};
use crate::sparkle_updates::SparkleUpdate;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use tempfile::Builder;

const SELF_BUNDLE_ID: &str = "com.yumore.osxutility.unified";
const REQUEST_FILE_NAME: &str = "request.json";
const HELPER_FILE_NAME: &str = "osxutility-update-helper";
const MAX_REQUEST_BYTES: u64 = 32 * 1024;
const MAX_HELPER_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PARENT_WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct HandoffStatus {
    pub(super) succeeded: bool,
    pub(super) message: String,
}

#[derive(Deserialize, Serialize)]
struct SelfUpdateRequest {
    parent_pid: u32,
    bundle_path: String,
    app_name: String,
    app_version: String,
    app_build_version: Option<String>,
    feed_url: String,
    public_key: String,
    installed_version: String,
    latest_version: String,
    archive_build_version: String,
    release_url: Option<String>,
    download_url: String,
    archive_signature: String,
    archive_length: Option<u64>,
}

pub(super) fn launch(update: &SparkleUpdate) -> Result<(), String> {
    if !sparkle_installer::can_install(&update.app, update) {
        return Err("The update does not contain a supported signed HTTPS archive.".to_owned());
    }
    let bundle_path = PathBuf::from(&update.app.location)
        .canonicalize()
        .map_err(|error| format!("Could not resolve the installed app bundle: {error}"))?;
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Could not resolve the running app executable: {error}"))?;
    if !executable.starts_with(&bundle_path)
        || update.app.bundle_identifier.as_deref() != Some(SELF_BUNDLE_ID)
    {
        return Err(
            "Self-update can only run from the installed OSXUtility app bundle.".to_owned(),
        );
    }

    let metadata = fs::symlink_metadata(&executable)
        .map_err(|error| format!("Could not inspect the running app executable: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_HELPER_BYTES
    {
        return Err("The running app executable is not a bounded regular file.".to_owned());
    }

    let handoff_dir = Builder::new()
        .prefix("osxutility-self-update-")
        .tempdir()
        .map_err(|error| format!("Could not create a private update handoff: {error}"))?;
    fs::set_permissions(handoff_dir.path(), fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not secure the update handoff: {error}"))?;
    let helper_path = handoff_dir.path().join(HELPER_FILE_NAME);
    fs::copy(&executable, &helper_path)
        .map_err(|error| format!("Could not prepare the detached update helper: {error}"))?;
    fs::set_permissions(&helper_path, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not secure the detached update helper: {error}"))?;

    let feed_url = update
        .app
        .sparkle_feed_url
        .as_deref()
        .ok_or_else(|| "The installed app has no update feed URL.".to_owned())?;
    let public_key = update
        .app
        .sparkle_public_key
        .as_deref()
        .ok_or_else(|| "The installed app has no Sparkle public key.".to_owned())?;
    let request = SelfUpdateRequest {
        parent_pid: std::process::id(),
        bundle_path: bundle_path.to_string_lossy().into_owned(),
        app_name: update.app.name.clone(),
        app_version: update.app.version.clone(),
        app_build_version: update.app.build_version.clone(),
        feed_url: feed_url.to_owned(),
        public_key: public_key.to_owned(),
        installed_version: update.installed_version.clone(),
        latest_version: update.latest_version.clone(),
        archive_build_version: update.archive_build_version.clone(),
        release_url: update.update_url.clone(),
        download_url: update
            .download_url
            .clone()
            .ok_or_else(|| "The update has no download URL.".to_owned())?,
        archive_signature: update
            .archive_signature
            .clone()
            .ok_or_else(|| "The update has no archive signature.".to_owned())?,
        archive_length: update.archive_length,
    };
    let request_bytes = serde_json::to_vec(&request)
        .map_err(|error| format!("Could not encode the update handoff: {error}"))?;
    if request_bytes.len() as u64 > MAX_REQUEST_BYTES {
        return Err("The update handoff exceeds its size limit.".to_owned());
    }
    let request_path = handoff_dir.path().join(REQUEST_FILE_NAME);
    let mut request_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&request_path)
        .map_err(|error| format!("Could not create the update handoff request: {error}"))?;
    request_file
        .write_all(&request_bytes)
        .and_then(|()| request_file.sync_all())
        .map_err(|error| format!("Could not write the update handoff request: {error}"))?;

    Command::new(&helper_path)
        .arg("--internal-self-update-worker")
        .arg(&request_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start the detached update helper: {error}"))?;
    std::mem::forget(handoff_dir);
    Ok(())
}

pub(super) fn run_worker() -> i32 {
    let mut arguments = std::env::args_os().skip(2);
    let Some(request_path) = arguments.next().map(PathBuf::from) else {
        eprintln!("Self-update helper request path is missing.");
        return 2;
    };
    if arguments.next().is_some() {
        eprintln!("Self-update helper received unexpected arguments.");
        return 2;
    }
    match run_request(&request_path) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("OSXUtility self-update failed: {error}");
            1
        }
    }
}

pub(super) fn take_status() -> Option<HandoffStatus> {
    let path = status_path().ok()?;
    let metadata = fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 4096 {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .ok()?
        .take(4097)
        .read_to_end(&mut bytes)
        .ok()?;
    let _ = fs::remove_file(path);
    if bytes.len() > 4096 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn run_request(request_path: &Path) -> Result<(), String> {
    let request_dir = validate_request_location(request_path)?;
    let request = read_request(request_path)?;
    let wait_result = wait_for_parent_exit(request.parent_pid);
    let install_result = wait_result.and_then(|()| install_requested_update(&request));
    let mut status = match &install_result {
        Ok(()) => HandoffStatus {
            succeeded: true,
            message: "self_update_installed".to_owned(),
        },
        Err(error) => HandoffStatus {
            succeeded: false,
            message: format!("self_update_install_failed: {error}"),
        },
    };
    let status_error = write_status(&status).err();
    let relaunch_error = relaunch_app(Path::new(&request.bundle_path)).err();
    if let Some(error) = relaunch_error.as_ref() {
        status.succeeded = false;
        status.message = format!("self_update_relaunch_failed: {error}");
        let _ = write_status(&status);
    } else if let Some(error) = status_error {
        eprintln!("Could not persist self-update status: {error}");
    }
    let _ = fs::remove_dir_all(request_dir);
    install_result?;
    if let Some(error) = relaunch_error {
        return Err(error);
    }
    Ok(())
}

fn validate_request_location(request_path: &Path) -> Result<PathBuf, String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Could not resolve the update helper executable: {error}"))?;
    let helper_dir = executable
        .parent()
        .ok_or_else(|| "The update helper directory is unavailable.".to_owned())?;
    let request_metadata = fs::symlink_metadata(request_path)
        .map_err(|error| format!("Could not inspect the update request: {error}"))?;
    if !request_metadata.is_file()
        || request_metadata.file_type().is_symlink()
        || request_metadata.len() > MAX_REQUEST_BYTES
        || request_metadata.uid() != unsafe { libc::geteuid() }
        || request_metadata.mode() & 0o077 != 0
    {
        return Err("The update request is not a private bounded regular file.".to_owned());
    }
    let request_path = request_path
        .canonicalize()
        .map_err(|error| format!("Could not resolve the update request: {error}"))?;
    let request_parent = request_path
        .parent()
        .ok_or_else(|| "The update request directory is unavailable.".to_owned())?;
    let directory_metadata = fs::symlink_metadata(request_parent)
        .map_err(|error| format!("Could not inspect the update request directory: {error}"))?;
    if request_parent != helper_dir
        || request_path.file_name().and_then(|name| name.to_str()) != Some(REQUEST_FILE_NAME)
        || !directory_metadata.is_dir()
        || directory_metadata.file_type().is_symlink()
        || directory_metadata.uid() != unsafe { libc::geteuid() }
        || directory_metadata.mode() & 0o077 != 0
    {
        return Err("The update request is outside the private helper directory.".to_owned());
    }
    Ok(request_parent.to_path_buf())
}

fn read_request(path: &Path) -> Result<SelfUpdateRequest, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|error| format!("Could not open the update request: {error}"))?
        .take(MAX_REQUEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read the update request: {error}"))?;
    if bytes.len() as u64 > MAX_REQUEST_BYTES {
        return Err("The update request exceeds its size limit.".to_owned());
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("The update request is invalid: {error}"))
}

fn wait_for_parent_exit(parent_pid: u32) -> Result<(), String> {
    if parent_pid <= 1 || parent_pid == std::process::id() {
        return Err("The update request has an invalid parent process.".to_owned());
    }
    let started = std::time::Instant::now();
    while unsafe { libc::getppid() } == parent_pid as libc::pid_t {
        if started.elapsed() >= MAX_PARENT_WAIT {
            return Err("OSXUtility did not close before the update handoff timed out.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

fn install_requested_update(request: &SelfUpdateRequest) -> Result<(), String> {
    let bundle_path = PathBuf::from(&request.bundle_path)
        .canonicalize()
        .map_err(|error| format!("Could not resolve the installed app bundle: {error}"))?;
    let info = sparkle_installer::read_bundle_info(&bundle_path)?;
    if sparkle_installer::value(&info, "CFBundleIdentifier")
        != Some("com.yumore.osxutility.unified")
        || sparkle_installer::value(&info, "SUFeedURL") != Some(request.feed_url.as_str())
        || sparkle_installer::value(&info, "SUPublicEDKey").map(str::trim)
            != Some(request.public_key.trim())
        || ![
            sparkle_installer::value(&info, "CFBundleVersion"),
            sparkle_installer::value(&info, "CFBundleShortVersionString"),
        ]
        .into_iter()
        .flatten()
        .any(|version| version == request.installed_version)
    {
        return Err("Installed app identity or version changed since the update check.".to_owned());
    }
    sparkle_installer::verify_code_signature(&bundle_path)?;

    let app = InstalledApp {
        name: request.app_name.clone(),
        version: request.app_version.clone(),
        source: "OSXUtility",
        location: bundle_path.to_string_lossy().into_owned(),
        bundle_identifier: Some("com.yumore.osxutility.unified".to_owned()),
        build_version: request.app_build_version.clone(),
        sparkle_feed_url: Some(request.feed_url.clone()),
        sparkle_public_key: Some(request.public_key.clone()),
        has_app_store_receipt: false,
        port_name: None,
    };
    let update = SparkleUpdate {
        app,
        name: request.app_name.clone(),
        installed_version: request.installed_version.clone(),
        latest_version: request.latest_version.clone(),
        archive_build_version: request.archive_build_version.clone(),
        update_url: request.release_url.clone(),
        download_url: Some(request.download_url.clone()),
        archive_signature: Some(request.archive_signature.clone()),
        archive_length: request.archive_length,
    };
    let (sender, _receiver) = mpsc::channel::<InstallEvent>();
    sparkle_installer::install(&update.app, &update, &sender)
}

fn relaunch_app(bundle_path: &Path) -> Result<(), String> {
    let mut command = Command::new("/usr/bin/open");
    command
        .arg("-a")
        .arg(bundle_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not relaunch OSXUtility: {error}"))
}

fn write_status(status: &HandoffStatus) -> Result<(), String> {
    let path = status_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "The update status directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create the update status directory: {error}"))?;
    let metadata = fs::symlink_metadata(parent)
        .map_err(|error| format!("Could not inspect the update status directory: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("The update status directory is not a regular directory.".to_owned());
    }
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not secure the update status directory: {error}"))?;
    let bytes = serde_json::to_vec(status)
        .map_err(|error| format!("Could not encode update status: {error}"))?;
    if bytes.len() > 4096 {
        return Err("The update status exceeds its size limit.".to_owned());
    }
    let mut temporary = Builder::new()
        .prefix(".self-update-status-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create update status state: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write update status: {error}"))?;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("Could not secure update status: {error}"))?;
    temporary
        .persist(path)
        .map_err(|error| format!("Could not replace update status: {}", error.error))?;
    Ok(())
}

fn status_path() -> Result<PathBuf, String> {
    let preferences = crate::user_preferences::preferences_path()?;
    let directory = preferences
        .parent()
        .ok_or_else(|| "The update status directory is unavailable.".to_owned())?;
    Ok(directory.join("self-update-status.json"))
}
