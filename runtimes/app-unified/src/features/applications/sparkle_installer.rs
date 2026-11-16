#[cfg(target_os = "macos")]
use crate::applications::InstalledApp;
#[cfg(target_os = "macos")]
use crate::sparkle_updates::SparkleUpdate;
#[cfg(target_os = "macos")]
use ed25519_dalek::{Signature, VerifyingKey};
#[cfg(target_os = "macos")]
use memmap2::MmapOptions;
#[cfg(target_os = "macos")]
use std::fs::{self, File, OpenOptions};
#[cfg(target_os = "macos")]
use std::io::Read;
#[cfg(target_os = "macos")]
use std::path::{Component, Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::sync::mpsc::Sender;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
const MAX_ARCHIVE_BYTES: u64 = 1_500_000_000;
#[cfg(target_os = "macos")]
const MAX_EXTRACTED_BYTES: u64 = 8_000_000_000;
#[cfg(target_os = "macos")]
const MAX_ARCHIVE_ENTRIES: usize = 200_000;
#[cfg(target_os = "macos")]
const COMMAND_TIMEOUT: Duration = Duration::from_secs(300);
#[cfg(target_os = "macos")]
const BACKUP_SUFFIX: &str = ".osxutility-backup";
#[cfg(target_os = "macos")]
const MAX_RECOVERY_BACKUPS_PER_START: usize = 6;

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub(super) enum InstallEvent {
    Progress(Option<u8>),
    Log(String),
    Finished(Result<(), String>),
}

#[cfg(target_os = "macos")]
pub(super) fn can_install(app: &InstalledApp, update: &SparkleUpdate) -> bool {
    let Some(download) = update
        .download_url
        .as_deref()
        .and_then(|value| url::Url::parse(value).ok())
    else {
        return false;
    };
    let signature = update.archive_signature.as_deref().and_then(|value| {
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, value).ok()
    });
    let public_key = app.sparkle_public_key.as_deref().and_then(|value| {
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, value.trim()).ok()
    });
    let valid_public_key = public_key
        .as_deref()
        .and_then(|bytes| <&[u8; 32]>::try_from(bytes).ok())
        .is_some_and(|bytes| VerifyingKey::from_bytes(bytes).is_ok());
    download.scheme() == "https"
        && download.host_str().is_some()
        && download.username().is_empty()
        && download.password().is_none()
        && matches!(
            download
                .path()
                .rsplit('.')
                .next()
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("zip" | "dmg")
        )
        && signature.is_some_and(|bytes| bytes.len() == 64)
        && valid_public_key
        && update
            .archive_length
            .is_none_or(|length| (1..=MAX_ARCHIVE_BYTES).contains(&length))
        && app
            .bundle_identifier
            .as_deref()
            .is_some_and(|identifier| !identifier.is_empty())
}

#[cfg(target_os = "macos")]
pub(super) fn install(
    app: &InstalledApp,
    update: &SparkleUpdate,
    events: &Sender<InstallEvent>,
) -> Result<(), String> {
    if !can_install(app, update) {
        return Err(
            "Sparkle update does not contain a supported, signed HTTPS archive.".to_owned(),
        );
    }
    let target = PathBuf::from(&app.location);
    let expected_bundle_id = app
        .bundle_identifier
        .as_deref()
        .ok_or_else(|| "Installed application has no bundle identifier.".to_owned())?;
    let installed_info = read_bundle_info(&target)?;
    if value(&installed_info, "CFBundleIdentifier") != Some(expected_bundle_id)
        || value(&installed_info, "SUPublicEDKey").map(str::trim)
            != app.sparkle_public_key.as_deref().map(str::trim)
    {
        return Err(
            "Installed app identity or Sparkle public key changed since the update check."
                .to_owned(),
        );
    }
    if ![
        value(&installed_info, "CFBundleVersion"),
        value(&installed_info, "CFBundleShortVersionString"),
    ]
    .into_iter()
    .flatten()
    .any(|version| version == update.installed_version)
    {
        return Err("Installed app version changed since the update check.".to_owned());
    }
    if application_is_running(&target)? {
        return Err(
            "The application is running; close it before downloading the update.".to_owned(),
        );
    }
    let download_url = update
        .download_url
        .as_deref()
        .ok_or_else(|| "Sparkle update has no download URL.".to_owned())?;
    let workspace = tempfile::Builder::new()
        .prefix("osxutility-sparkle-update-")
        .tempdir()
        .map_err(|error| format!("Could not create a private update workspace: {error}"))?;
    let extension = url::Url::parse(download_url)
        .ok()
        .and_then(|url| url.path().rsplit('.').next().map(str::to_ascii_lowercase))
        .ok_or_else(|| "Sparkle archive type is invalid.".to_owned())?;
    let archive = workspace.path().join(format!("update.{extension}"));

    emit(
        events,
        InstallEvent::Log(format!("Downloading signed update for {}.", app.name)),
    );
    emit(events, InstallEvent::Progress(Some(0)));
    download_archive(download_url, &archive, update.archive_length, events)?;
    emit(events, InstallEvent::Progress(None));

    emit(
        events,
        InstallEvent::Log("Verifying Sparkle EdDSA archive signature.".to_owned()),
    );
    verify_archive(
        &archive,
        update.archive_signature.as_deref().unwrap_or_default(),
        app.sparkle_public_key.as_deref().unwrap_or_default(),
        update.archive_length,
    )?;

    let extracted = workspace.path().join("extracted");
    fs::create_dir(&extracted)
        .map_err(|error| format!("Could not create the extraction directory: {error}"))?;
    emit(
        events,
        InstallEvent::Log("Archive signature verified; extracting application.".to_owned()),
    );
    let replacement = match extension.as_str() {
        "zip" => {
            extract_zip(&archive, &extracted)?;
            find_application(&extracted, expected_bundle_id)?
        }
        "dmg" => extract_dmg(&archive, &extracted, expected_bundle_id)?,
        _ => return Err("Only signed ZIP and DMG Sparkle updates are supported.".to_owned()),
    };

    emit(
        events,
        InstallEvent::Log("Installing the verified application bundle.".to_owned()),
    );
    install_replacement(
        &replacement,
        &target,
        expected_bundle_id,
        &update.latest_version,
        &update.archive_build_version,
    )?;
    emit(events, InstallEvent::Progress(Some(100)));
    emit(
        events,
        InstallEvent::Log("Sparkle update installed and code signature verified.".to_owned()),
    );
    drop(workspace);
    Ok(())
}

#[cfg(target_os = "macos")]
fn emit(events: &Sender<InstallEvent>, event: InstallEvent) {
    if let InstallEvent::Log(message) = &event {
        crate::operation_log::record(&format!("[Applications] {message}"));
    }
    let _ = events.send(event);
}

#[cfg(target_os = "macos")]
fn download_archive(
    url: &str,
    destination: &Path,
    expected_length: Option<u64>,
    events: &Sender<InstallEvent>,
) -> Result<(), String> {
    let curl = crate::platform::curl_executable()
        .ok_or_else(|| "curl is unavailable on this system.".to_owned())?;
    let diagnostics = destination.with_extension("curl.log");
    let stderr = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&diagnostics)
        .map_err(|error| format!("Could not create download diagnostics: {error}"))?;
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
        &COMMAND_TIMEOUT.as_secs().to_string(),
        "--max-filesize",
        &MAX_ARCHIVE_BYTES.to_string(),
        "--output",
    ]);
    command
        .arg(destination)
        .arg("--write-out")
        .arg("%{http_code}")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(stderr));
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    let started = Instant::now();
    let mut last_percent = None;
    if expected_length.is_none() {
        emit(events, InstallEvent::Progress(None));
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not check download status: {error}"));
            }
        }
        if started.elapsed() >= COMMAND_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Sparkle archive download exceeded five minutes.".to_owned());
        }
        let bytes = fs::metadata(destination)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if bytes > MAX_ARCHIVE_BYTES || expected_length.is_some_and(|length| bytes > length) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Sparkle archive exceeded its advertised size limit.".to_owned());
        }
        let percent = expected_length
            .map(|length| ((bytes.saturating_mul(100) / length.max(1)).min(99)) as u8);
        if percent != last_percent {
            emit(events, InstallEvent::Progress(percent));
            last_percent = percent;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let mut response = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout
            .read_to_string(&mut response)
            .map_err(|error| format!("Could not read download status: {error}"))?;
    }
    let mut diagnostic_bytes = Vec::new();
    if let Ok(file) = File::open(&diagnostics) {
        let _ = file.take(16 * 1024).read_to_end(&mut diagnostic_bytes);
    }
    let _ = fs::remove_file(&diagnostics);
    let diagnostics = String::from_utf8_lossy(&diagnostic_bytes);
    let byte_count = fs::metadata(destination)
        .map_err(|error| format!("Downloaded archive is unavailable: {error}"))?
        .len();
    if !status.success()
        || !response
            .parse::<u16>()
            .is_ok_and(|code| (200..300).contains(&code))
        || byte_count == 0
        || byte_count > MAX_ARCHIVE_BYTES
        || expected_length.is_some_and(|length| length != byte_count)
    {
        return Err(format!(
            "Sparkle archive download failed or returned an unexpected size/status. {}",
            diagnostics.trim()
        ));
    }
    emit(events, InstallEvent::Progress(Some(100)));
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_archive(
    archive: &Path,
    signature: &str,
    public_key: &str,
    expected_length: Option<u64>,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(archive)
        .map_err(|error| format!("Could not inspect downloaded archive: {error}"))?;
    let length = metadata.len();
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || length == 0
        || length > MAX_ARCHIVE_BYTES
        || expected_length.is_some_and(|expected| expected != length)
    {
        return Err("Downloaded archive size is invalid.".to_owned());
    }
    let signature =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, signature.trim())
            .map_err(|_| "Sparkle EdDSA signature is not valid base64.".to_owned())?;
    let signature: [u8; 64] = signature
        .try_into()
        .map_err(|_| "Sparkle EdDSA signature must contain 64 bytes.".to_owned())?;
    let signature = Signature::from_bytes(&signature);
    let public_key = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        public_key.trim(),
    )
    .map_err(|_| "The installed app's Sparkle public key is not valid base64.".to_owned())?;
    let public_key: [u8; 32] = public_key
        .try_into()
        .map_err(|_| "The installed app's Sparkle public key must contain 32 bytes.".to_owned())?;
    let key = VerifyingKey::from_bytes(&public_key)
        .map_err(|_| "The installed app's Sparkle public key is invalid.".to_owned())?;
    let file = File::open(archive)
        .map_err(|error| format!("Could not open downloaded archive: {error}"))?;
    // The private workspace prevents another process from replacing this file while it is mapped.
    let data = unsafe { MmapOptions::new().map(&file) }.map_err(|error| {
        format!("Could not map the downloaded archive for verification: {error}")
    })?;
    key.verify_strict(&data, &signature)
        .map_err(|_| "Sparkle EdDSA archive signature verification failed.".to_owned())
}

#[cfg(target_os = "macos")]
fn extract_zip(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|error| format!("Could not open Sparkle ZIP archive: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("Sparkle ZIP archive is invalid: {error}"))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err("Sparkle ZIP archive contains too many entries.".to_owned());
    }
    let mut expanded = 0_u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not inspect ZIP entry: {error}"))?;
        let name = entry
            .enclosed_name()
            .ok_or_else(|| "Sparkle ZIP contains an unsafe path.".to_owned())?;
        if name
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err("Sparkle ZIP contains an unsafe path component.".to_owned());
        }
        let entry_size = entry.size();
        let is_symlink = entry.is_symlink();
        let is_file = entry.is_file();
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if !matches!(file_type, 0 | 0o100000 | 0o040000 | 0o120000) || mode & 0o7000 != 0 {
                return Err(
                    "Sparkle ZIP contains an unsupported special or privileged file.".to_owned(),
                );
            }
        }
        if is_symlink {
            if entry_size > 4096 {
                return Err("Sparkle ZIP contains an oversized symbolic link target.".to_owned());
            }
            let entry_root = name
                .components()
                .next()
                .ok_or_else(|| "Sparkle ZIP contains an empty application path.".to_owned())?;
            let mut resolved = name
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .components()
                .map(|component| component.as_os_str().to_os_string())
                .collect::<Vec<_>>();
            let mut target = Vec::with_capacity(entry_size as usize);
            entry
                .take(4097)
                .read_to_end(&mut target)
                .map_err(|error| format!("Could not inspect ZIP symbolic link: {error}"))?;
            if target.len() > 4096 {
                return Err("Sparkle ZIP contains an oversized symbolic link target.".to_owned());
            }
            let target = std::str::from_utf8(&target)
                .map_err(|_| "Sparkle ZIP contains a non-UTF-8 symbolic link target.".to_owned())?;
            let target_path = Path::new(target);
            if target_path.is_absolute() {
                return Err("Sparkle ZIP contains an absolute symbolic link.".to_owned());
            }
            for component in target_path.components() {
                match component {
                    Component::Normal(value) => resolved.push(value.to_os_string()),
                    Component::CurDir => {}
                    Component::ParentDir if resolved.len() > 1 => {
                        resolved.pop();
                    }
                    _ => return Err("Sparkle ZIP symbolic link escapes its app bundle.".to_owned()),
                }
            }
            if resolved.first().map(std::ffi::OsString::as_os_str) != Some(entry_root.as_os_str()) {
                return Err("Sparkle ZIP symbolic link escapes its app bundle.".to_owned());
            }
        }
        if is_file || is_symlink {
            expanded = expanded.saturating_add(entry_size);
            if expanded > MAX_EXTRACTED_BYTES {
                return Err("Sparkle ZIP expands beyond the 8 GB safety limit.".to_owned());
            }
        }
    }
    let mut ditto = Command::new("/usr/bin/ditto");
    ditto.args(["-x", "-k"]).arg(archive_path).arg(destination);
    run_command(ditto, COMMAND_TIMEOUT).map(|_| ())
}

#[cfg(target_os = "macos")]
fn extract_dmg(archive: &Path, destination: &Path, bundle_id: &str) -> Result<PathBuf, String> {
    let mount_point = destination.join("mounted");
    fs::create_dir(&mount_point)
        .map_err(|error| format!("Could not create a DMG mount point: {error}"))?;
    let mut attach_attempted = false;
    let result = (|| {
        let mut attach = Command::new("/usr/bin/hdiutil");
        attach
            .args(["attach", "-nobrowse", "-readonly", "-quiet"])
            .arg(archive)
            .arg("-mountpoint")
            .arg(&mount_point);
        attach_attempted = true;
        run_command(attach, Duration::from_secs(120))?;
        let source_app = find_application(&mount_point, bundle_id)?;
        let copied = destination.join(
            source_app
                .file_name()
                .ok_or_else(|| "Mounted application name is invalid.".to_owned())?,
        );
        copy_application_bundle(&source_app, &copied)?;
        Ok(copied)
    })();
    if attach_attempted {
        let detach = run_tool(
            "/usr/bin/hdiutil",
            &["detach", "-quiet"],
            Some(&mount_point),
            None,
            Duration::from_secs(60),
        );
        match (result, detach) {
            (Ok(path), Ok(_)) => return Ok(path),
            (Err(error), Ok(_)) => return Err(error),
            (Ok(_), Err(detach_error)) => {
                return Err(format!(
                    "Could not detach the read-only update disk image: {detach_error}"
                ));
            }
            (Err(error), Err(detach_error)) => {
                return Err(format!(
                    "{error}; the disk image also could not be detached: {detach_error}"
                ));
            }
        }
    }
    result
}

#[cfg(target_os = "macos")]
fn find_application(root: &Path, bundle_id: &str) -> Result<PathBuf, String> {
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("Could not inspect extracted application: {error}"))?;
        for entry in entries {
            visited += 1;
            if visited > MAX_ARCHIVE_ENTRIES {
                return Err("Sparkle archive contains too many filesystem entries.".to_owned());
            }
            let entry =
                entry.map_err(|error| format!("Could not read extracted entry: {error}"))?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("Could not inspect extracted entry: {error}"))?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            {
                if bundle_identifier(&path).ok().as_deref() == Some(bundle_id) {
                    return Ok(path);
                }
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            }
        }
    }
    Err("Sparkle archive contains no app with the installed Bundle ID.".to_owned())
}

#[cfg(target_os = "macos")]
fn install_replacement(
    replacement: &Path,
    destination: &Path,
    bundle_id: &str,
    expected_version: &str,
    expected_build_version: &str,
) -> Result<(), String> {
    let parent = destination
        .parent()
        .ok_or_else(|| "Application install parent directory is unavailable.".to_owned())?;
    let parent_metadata = fs::symlink_metadata(parent)
        .map_err(|error| format!("Could not inspect application install directory: {error}"))?;
    if !parent_metadata.is_dir() || parent_metadata.file_type().is_symlink() {
        return Err("Application install directory is not a real directory.".to_owned());
    }
    if bundle_identifier(destination)? != bundle_id {
        return Err("Installed application's Bundle ID changed during update.".to_owned());
    }
    if bundle_identifier(replacement)? != bundle_id {
        return Err("Updated application's Bundle ID does not match the installed app.".to_owned());
    }
    let replacement_info = read_bundle_info(replacement)?;
    if value(&replacement_info, "CFBundleShortVersionString") != Some(expected_version)
        && value(&replacement_info, "CFBundleVersion") != Some(expected_version)
        && value(&replacement_info, "CFBundleVersion") != Some(expected_build_version)
        && value(&replacement_info, "CFBundleShortVersionString") != Some(expected_build_version)
    {
        return Err(format!(
            "Updated app version does not match expected version {expected_version}."
        ));
    }
    ensure_backup_recovered(destination, bundle_id)?;
    if application_is_running(destination)? {
        return Err(
            "The application is running; close it before installing the update.".to_owned(),
        );
    }
    verify_code_signature(replacement)?;
    verify_stable_team(destination, replacement)?;

    let staging_dir = tempfile::Builder::new()
        .prefix(".osxutility-sparkle-stage-")
        .tempdir_in(parent)
        .map_err(|error| format!("Could not create a staging directory beside the app: {error}"))?;
    let staged = staging_dir.path().join(
        destination
            .file_name()
            .ok_or_else(|| "Application destination name is invalid.".to_owned())?,
    );
    copy_application_bundle(replacement, &staged)?;
    verify_code_signature(&staged)?;
    verify_stable_team(destination, &staged)?;
    if application_is_running(destination)? {
        return Err(
            "The application started during download; the installed app was left unchanged."
                .to_owned(),
        );
    }

    let backup = parent.join(format!(
        ".{}{}",
        destination.file_name().unwrap().to_string_lossy(),
        BACKUP_SUFFIX
    ));
    if fs::symlink_metadata(&backup).is_ok() {
        return Err("An unresolved application update backup already exists.".to_owned());
    }
    fs::rename(destination, &backup).map_err(|error| {
        format!("Could not move the current app to its rollback backup: {error}")
    })?;
    let commit = (|| {
        fs::rename(&staged, destination)
            .map_err(|error| format!("Could not move the staged app into place: {error}"))?;
        if bundle_identifier(destination)? != bundle_id {
            return Err(
                "Installed application's Bundle ID failed post-install verification.".to_owned(),
            );
        }
        verify_code_signature(destination)?;
        Ok(())
    })();
    if let Err(error) = commit {
        if fs::symlink_metadata(destination).is_ok() {
            let _ = fs::remove_dir_all(destination);
        }
        if let Err(rollback_error) = fs::rename(&backup, destination) {
            return Err(format!(
                "{error}; automatic rollback failed and backup remains at {}: {rollback_error}",
                backup.display()
            ));
        }
        return Err(error);
    }
    let _ = fs::remove_dir_all(&backup);
    drop(staging_dir);
    Ok(())
}

#[cfg(target_os = "macos")]
fn ensure_backup_recovered(destination: &Path, expected_bundle_id: &str) -> Result<(), String> {
    let parent = destination
        .parent()
        .ok_or_else(|| "Application parent directory is unavailable.".to_owned())?;
    let backup = parent.join(format!(
        ".{}{}",
        destination.file_name().unwrap().to_string_lossy(),
        BACKUP_SUFFIX
    ));
    match fs::symlink_metadata(&backup) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Could not inspect update backup: {error}")),
        Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
            return Err("Update backup is not a real application directory.".to_owned())
        }
        Ok(_) => {}
    }
    match fs::symlink_metadata(destination) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return fs::rename(&backup, destination)
                .map_err(|error| format!("Could not restore interrupted update backup: {error}"));
        }
        Err(error) => return Err(format!("Could not inspect installed app: {error}")),
        Ok(_) => {}
    }
    if bundle_identifier(&backup)? != expected_bundle_id {
        return Err("An update backup with a different Bundle ID was preserved.".to_owned());
    }
    match bundle_identifier(destination) {
        Ok(id) if id != expected_bundle_id => {
            return Err(
                "Update backup and installed app Bundle IDs differ; both were preserved."
                    .to_owned(),
            )
        }
        Err(_) | Ok(_) => {}
    }
    if bundle_identifier(destination).ok().as_deref() == Some(expected_bundle_id) {
        match verify_code_signature_with_timeout(destination, Duration::from_secs(10)) {
            Ok(()) => {
                return fs::remove_dir_all(&backup).map_err(|error| {
                    format!("Could not remove a completed update backup: {error}")
                });
            }
            Err(error) if signature_check_uncertain(&error) => {
                return Err(format!("Could not confirm the installed app signature; both app and backup were preserved: {error}"));
            }
            Err(_) => {}
        }
    }
    if application_is_running_with_backup(destination, &backup)? {
        return Err("Interrupted update backup is waiting because the app is running.".to_owned());
    }
    let invalid = parent.join(format!(".osxutility-invalid-{}", unique_suffix()));
    fs::rename(destination, &invalid)
        .map_err(|error| format!("Could not move the invalid app aside for recovery: {error}"))?;
    if let Err(error) = fs::rename(&backup, destination) {
        let _ = fs::rename(&invalid, destination);
        return Err(format!(
            "Could not restore the interrupted update backup: {error}"
        ));
    }
    let _ = fs::remove_dir_all(invalid);
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn recover_interrupted_installs() -> Vec<String> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    let mut messages = Vec::new();
    let mut visited = 0_usize;
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        recover_walk(&root, 0, &mut visited, &mut messages);
    }
    messages
}

#[cfg(target_os = "macos")]
fn recover_walk(path: &Path, depth: usize, visited: &mut usize, messages: &mut Vec<String>) {
    if depth > 8 || *visited >= 20_000 || messages.len() >= MAX_RECOVERY_BACKUPS_PER_START {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        *visited += 1;
        if *visited >= 20_000 || messages.len() >= MAX_RECOVERY_BACKUPS_PER_START {
            return;
        }
        let candidate = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&candidate) else {
            continue;
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            continue;
        }
        if candidate
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.') && name.ends_with(BACKUP_SUFFIX))
        {
            let target_name = candidate
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .strip_prefix('.')
                .unwrap_or_default()
                .strip_suffix(BACKUP_SUFFIX)
                .unwrap_or_default();
            if target_name.is_empty() {
                continue;
            }
            let destination = candidate.with_file_name(target_name);
            let result = recover_backup(&candidate, &destination);
            messages.push(match result {
                Ok(message) => message,
                Err(error) => format!(
                    "Could not recover update backup {}: {error}",
                    candidate.display()
                ),
            });
        } else if candidate
            .extension()
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("app"))
        {
            recover_walk(&candidate, depth + 1, visited, messages);
        }
    }
}

#[cfg(target_os = "macos")]
fn recover_backup(backup: &Path, destination: &Path) -> Result<String, String> {
    if fs::symlink_metadata(backup)
        .map_err(|error| format!("Could not inspect update backup: {error}"))?
        .file_type()
        .is_symlink()
    {
        return Err("update backup is a symbolic link".to_owned());
    }
    match fs::symlink_metadata(destination) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::rename(backup, destination)
                .map_err(|error| format!("Could not restore backup: {error}"))?;
            return Ok(format!(
                "Restored interrupted app update at {}.",
                destination.display()
            ));
        }
        Err(error) => return Err(format!("Could not inspect installed app: {error}")),
        Ok(_) => {}
    }
    let backup_id = bundle_identifier(backup)?;
    match bundle_identifier(destination) {
        Ok(id) if id != backup_id => {
            return Err("backup Bundle ID differs from the app at the destination".to_owned())
        }
        Err(_) => {}
        _ => {}
    }
    if bundle_identifier(destination).ok().as_deref() == Some(backup_id.as_str()) {
        match verify_code_signature_with_timeout(destination, Duration::from_secs(10)) {
            Ok(()) => {
                fs::remove_dir_all(backup)
                    .map_err(|error| format!("Could not remove completed backup: {error}"))?;
                return Ok(format!(
                    "Removed completed app update backup for {}.",
                    destination.display()
                ));
            }
            Err(error) if signature_check_uncertain(&error) => {
                return Err(format!("Could not confirm the installed app signature; both app and backup were preserved: {error}"));
            }
            Err(_) => {}
        }
    }
    if application_is_running_with_backup(destination, backup)? {
        return Err("the app is running; the backup is retained for the next startup".to_owned());
    }
    let invalid = destination.with_file_name(format!(".osxutility-recovery-{}", unique_suffix()));
    fs::rename(destination, &invalid)
        .map_err(|error| format!("Could not move incomplete app aside: {error}"))?;
    if let Err(error) = fs::rename(backup, destination) {
        let _ = fs::rename(&invalid, destination);
        return Err(format!("Could not restore backup: {error}"));
    }
    let _ = fs::remove_dir_all(invalid);
    Ok(format!(
        "Restored the previous app version at {}.",
        destination.display()
    ))
}

#[cfg(target_os = "macos")]
fn bundle_identifier(application: &Path) -> Result<String, String> {
    let info = read_bundle_info(application)?;
    value(&info, "CFBundleIdentifier")
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no Bundle ID.", application.display()))
}

#[cfg(target_os = "macos")]
pub(super) fn read_bundle_info(application: &Path) -> Result<serde_json::Value, String> {
    let metadata = fs::symlink_metadata(application)
        .map_err(|error| format!("Could not inspect application bundle: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("Application bundle must be a real directory, not a symlink.".to_owned());
    }
    let info = application.join("Contents/Info.plist");
    let info_metadata = fs::symlink_metadata(&info)
        .map_err(|error| format!("Could not inspect application Info.plist: {error}"))?;
    if !info_metadata.is_file()
        || info_metadata.file_type().is_symlink()
        || info_metadata.len() > 1_000_000
    {
        return Err("Application Info.plist is not a bounded regular file.".to_owned());
    }
    let mut command = Command::new("/usr/bin/plutil");
    command
        .args(["-convert", "json", "-o", "-"])
        .arg(&info)
        .stdin(Stdio::null());
    let output =
        crate::applications::run_bounded_command(&mut command, Duration::from_secs(5), 2_000_000)?;
    if !output.status.success() || output.truncated {
        return Err("Application Info.plist could not be parsed.".to_owned());
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Application Info.plist JSON is invalid: {error}"))
}

#[cfg(target_os = "macos")]
pub(super) fn value<'a>(info: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    info.get(key).and_then(serde_json::Value::as_str)
}

#[cfg(target_os = "macos")]
fn application_is_running(application: &Path) -> Result<bool, String> {
    let info = read_bundle_info(application)?;
    let executable = bundle_executable(&info)?;
    application_executable_is_running(application, executable)
}

#[cfg(target_os = "macos")]
fn bundle_executable(info: &serde_json::Value) -> Result<&str, String> {
    value(info, "CFBundleExecutable")
        .filter(|name| !name.is_empty() && !name.contains('/') && *name != "." && *name != "..")
        .ok_or_else(|| "Application executable name is invalid.".to_owned())
}

#[cfg(target_os = "macos")]
fn application_executable_is_running(application: &Path, executable: &str) -> Result<bool, String> {
    let executable_path = application.join("Contents/MacOS").join(executable);
    let escaped = executable_path
        .to_string_lossy()
        .chars()
        .flat_map(|character| {
            if ".[](){}*+?^$|\\".contains(character) {
                vec!['\\', character]
            } else {
                vec![character]
            }
        })
        .collect::<String>();
    let pattern = format!("^({escaped})( |$)");
    let mut command = Command::new("/usr/bin/pgrep");
    command.args(["-f", &pattern]).stdin(Stdio::null());
    let output =
        crate::applications::run_bounded_command(&mut command, Duration::from_secs(3), 64 * 1024)?;
    if output.status.success() {
        Ok(true)
    } else if output.status.code() == Some(1) {
        Ok(false)
    } else {
        Err("Could not determine whether the application is running.".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn application_is_running_with_backup(application: &Path, backup: &Path) -> Result<bool, String> {
    let backup_info = read_bundle_info(backup)?;
    let backup_executable = bundle_executable(&backup_info)?;
    if application_executable_is_running(application, backup_executable)? {
        return Ok(true);
    }
    if let Ok(info) = read_bundle_info(application) {
        if let Ok(executable) = bundle_executable(&info) {
            if executable != backup_executable
                && application_executable_is_running(application, executable)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(target_os = "macos")]
pub(super) fn verify_code_signature(application: &Path) -> Result<(), String> {
    verify_code_signature_with_timeout(application, COMMAND_TIMEOUT)
}

#[cfg(target_os = "macos")]
fn verify_code_signature_with_timeout(application: &Path, timeout: Duration) -> Result<(), String> {
    run_tool(
        "/usr/bin/codesign",
        &["--verify", "--deep", "--strict"],
        Some(application),
        None,
        timeout,
    )
    .map(|_| ())
}

#[cfg(target_os = "macos")]
fn signature_check_uncertain(error: &str) -> bool {
    error.contains("timed out")
        || error.contains("Could not start")
        || error.contains("Could not wait")
        || error.contains("reader stopped unexpectedly")
}

#[cfg(target_os = "macos")]
fn verify_stable_team(old: &Path, new: &Path) -> Result<(), String> {
    let old_output = run_tool_output(
        "/usr/bin/codesign",
        &["-dv", "--verbose=4"],
        old,
        Duration::from_secs(30),
    )?;
    let new_output = run_tool_output(
        "/usr/bin/codesign",
        &["-dv", "--verbose=4"],
        new,
        Duration::from_secs(30),
    )?;
    let old_team = team_identifier(&old_output);
    let new_team = team_identifier(&new_output);
    if old_team.is_some() && new_team.is_some() && old_team != new_team {
        return Err("Updated app's signing Team ID does not match the installed app.".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn team_identifier(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("TeamIdentifier="))
        .filter(|team| !team.is_empty() && *team != "not set")
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn run_tool(
    executable: &str,
    leading_args: &[&str],
    path_argument: Option<&Path>,
    trailing_path: Option<&Path>,
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new(executable);
    command.args(leading_args);
    if let Some(path) = path_argument {
        command.arg(path);
    }
    if let Some(path) = trailing_path {
        command.arg(path);
    }
    run_command(command, timeout)
}

#[cfg(target_os = "macos")]
fn run_command(mut command: Command, timeout: Duration) -> Result<String, String> {
    let executable = command.get_program().to_string_lossy().into_owned();
    command.stdin(Stdio::null());
    let output = crate::applications::run_bounded_command(&mut command, timeout, 2_000_000)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}");
    if !output.status.success() || output.truncated {
        return Err(format!(
            "{} failed: {}",
            Path::new(&executable)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            combined.trim()
        ));
    }
    Ok(combined)
}

#[cfg(target_os = "macos")]
fn run_tool_output(
    executable: &str,
    args: &[&str],
    path: &Path,
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new(executable);
    command.args(args).arg(path).stdin(Stdio::null());
    let output = crate::applications::run_bounded_command(&mut command, timeout, 2_000_000)?;
    if !output.status.success() || output.truncated {
        return Err(format!(
            "{} did not return valid signing details.",
            executable
        ));
    }
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

#[cfg(target_os = "macos")]
fn copy_application_bundle(source: &Path, destination: &Path) -> Result<(), String> {
    validate_bundle_size_and_links(source)?;
    let mut ditto = Command::new("/usr/bin/ditto");
    ditto.arg(source).arg(destination);
    run_command(ditto, COMMAND_TIMEOUT).map(|_| ())
}

#[cfg(target_os = "macos")]
fn validate_bundle_size_and_links(root: &Path) -> Result<(), String> {
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0_usize;
    let mut total_size = 0_u64;
    while let Some(path) = pending.pop() {
        visited += 1;
        if visited > MAX_ARCHIVE_ENTRIES {
            return Err("Application bundle contains too many filesystem entries.".to_owned());
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Could not inspect app bundle entry: {error}"))?;
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&path)
                .map_err(|error| format!("Could not inspect app bundle symbolic link: {error}"))?;
            if !symlink_stays_inside(root, &path, &target) {
                return Err(
                    "Application bundle contains a symbolic link that escapes the bundle."
                        .to_owned(),
                );
            }
            total_size = total_size.saturating_add(metadata.len());
        } else if metadata.is_dir() {
            let entries = fs::read_dir(&path)
                .map_err(|error| format!("Could not read app bundle directory: {error}"))?;
            for entry in entries {
                let entry =
                    entry.map_err(|error| format!("Could not read app bundle entry: {error}"))?;
                pending.push(entry.path());
            }
        } else if metadata.is_file() {
            total_size = total_size.saturating_add(metadata.len());
        } else {
            return Err("Application bundle contains an unsupported special file.".to_owned());
        }
        if total_size > MAX_EXTRACTED_BYTES {
            return Err("Application bundle exceeds the 8 GB installation limit.".to_owned());
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn symlink_stays_inside(root: &Path, link: &Path, target: &Path) -> bool {
    if target.is_absolute() {
        return false;
    }
    let Ok(relative_link) = link.strip_prefix(root) else {
        return false;
    };
    let mut depth = relative_link
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    depth > 0
}

#[cfg(target_os = "macos")]
fn unique_suffix() -> String {
    let mut bytes = [0_u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        return format!("{}-{timestamp}", std::process::id());
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
