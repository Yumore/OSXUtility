use crate::{platform, security};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

const MAX_LOGICAL_DATABASE_BYTES: usize = 12 * 1024 * 1024;
const MAX_HASH_DATABASE_BYTES: usize = 12 * 1024 * 1024;
const MAX_IGNORE_DATABASE_BYTES: usize = 1024 * 1024;
const MAX_DOWNLOAD_TIME: Duration = Duration::from_secs(45);
const MAX_VALIDATION_TIME: Duration = Duration::from_secs(10 * 60);

const SOURCES: [(&str, &str, usize); 3] = [
    (
        "twinclams.ldb",
        "https://raw.githubusercontent.com/splunk/twinclams/master/twinclams.ldb",
        MAX_LOGICAL_DATABASE_BYTES,
    ),
    (
        "twinclams.hdb",
        "https://raw.githubusercontent.com/splunk/twinclams/master/twinclams.hdb",
        MAX_HASH_DATABASE_BYTES,
    ),
    (
        "twinwave.ign2",
        "https://raw.githubusercontent.com/splunk/twinclams/master/twinwave.ign2",
        MAX_IGNORE_DATABASE_BYTES,
    ),
];

pub struct UpdateReport {
    pub database: PathBuf,
    pub files: usize,
    pub total_bytes: usize,
}

pub fn active_database_directory() -> Option<PathBuf> {
    let versions = versions_directory()?;
    let metadata = fs::symlink_metadata(&versions).ok()?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return None;
    }
    let canonical_versions = versions.canonicalize().ok()?;
    let entries = fs::read_dir(&canonical_versions).ok()?;
    let current_database = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = fs::symlink_metadata(entry.path()).ok()?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return None;
            }
            if !entry.file_name().to_string_lossy().starts_with("version-") {
                return None;
            }
            let canonical = entry.path().canonicalize().ok()?;
            if !canonical.starts_with(&canonical_versions) || !has_signature_files(&canonical) {
                return None;
            }
            Some((entry.file_name(), canonical))
        })
        .max_by_key(|(name, _)| name.clone())
        .map(|(_, path)| path);
    current_database.or_else(|| legacy_active_database_directory(&canonical_versions))
}

fn legacy_active_database_directory(canonical_versions: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        static LEGACY_DATABASE_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
        let configured = LEGACY_DATABASE_PATH
            .get_or_init(|| {
                let output = Command::new("/usr/bin/defaults")
                    .args([
                        "read",
                        "com.yumore.OSXUtility",
                        "ClamAV.communityDatabaseDirectory",
                    ])
                    .output()
                    .ok()?;
                if !output.status.success() {
                    return None;
                }
                let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
                (!path.as_os_str().is_empty()).then_some(path)
            })
            .as_ref()?;
        // Swift stored UUID-named directories and the active path in UserDefaults.
        let metadata = fs::symlink_metadata(&configured).ok()?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return None;
        }
        let canonical = configured.canonicalize().ok()?;
        if canonical.parent() != Some(canonical_versions) || !has_signature_files(&canonical) {
            return None;
        }
        return Some(canonical);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = canonical_versions;
        None
    }
}

pub fn update() -> Result<UpdateReport, String> {
    let scanner = platform::clamav_executable()
        .ok_or_else(|| "Install clamscan to validate TwinClams community signatures.".to_owned())?;
    let curl = platform::curl_executable()
        .ok_or_else(|| "curl is unavailable for downloading TwinClams signatures.".to_owned())?;
    let versions = versions_directory()
        .ok_or_else(|| "Could not locate a per-user signature directory.".to_owned())?;
    fs::create_dir_all(&versions)
        .map_err(|error| format!("Could not create TwinClams directory: {error}"))?;
    set_private_directory_permissions(&versions)?;

    let stage_name = unique_name("staging")?;
    let staging = versions.join(&stage_name);
    fs::create_dir(&staging)
        .map_err(|error| format!("Could not create signature staging directory: {error}"))?;

    let staged = (|| {
        set_private_directory_permissions(&staging)?;
        let mut total_bytes = 0_usize;
        for (name, url, maximum_size) in SOURCES {
            let bytes = download(&curl, url, maximum_size)?;
            validate_content(name, &bytes)?;
            write_private_file(&staging.join(name), &bytes)?;
            total_bytes = total_bytes.saturating_add(bytes.len());
        }
        validate_database(&scanner, &staging)?;
        let version_name = unique_name("version")?;
        let installed = versions.join(version_name);
        fs::rename(&staging, &installed)
            .map_err(|error| format!("Could not activate validated signatures: {error}"))?;
        prune_old_versions(&versions, &installed);
        Ok(UpdateReport {
            database: installed,
            files: SOURCES.len(),
            total_bytes,
        })
    })();

    if staged.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    staged
}

fn download(executable: &Path, url: &str, maximum_size: usize) -> Result<Vec<u8>, String> {
    let mut child = Command::new(executable)
        .args([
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
            "--max-time",
            &MAX_DOWNLOAD_TIME.as_secs().to_string(),
            "--max-filesize",
            &maximum_size.to_string(),
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start TwinClams download: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("TwinClams download output was unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("TwinClams download error output was unavailable.")?;
    let exceeded = Arc::new(AtomicBool::new(false));
    let stdout_exceeded = Arc::clone(&exceeded);
    let stdout_reader = thread::spawn(move || read_bounded(stdout, maximum_size, stdout_exceeded));
    let stderr_reader = thread::spawn(move || security::read_capped(stderr));
    let started = Instant::now();
    let (status, timed_out) = loop {
        if exceeded.load(Ordering::Relaxed) {
            let _ = child.kill();
            break (child.wait().map_err(|error| error.to_string())?, false);
        }
        match child.try_wait() {
            Ok(Some(status)) => break (status, false),
            Ok(None) if started.elapsed() < MAX_DOWNLOAD_TIME => {
                thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                break (child.wait().map_err(|error| error.to_string())?, true);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for TwinClams download: {error}"));
            }
        }
    };
    let (bytes, output_exceeded) = stdout_reader
        .join()
        .map_err(|_| "TwinClams download output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read TwinClams download: {error}"))?;
    let (stderr, _) = stderr_reader
        .join()
        .map_err(|_| "TwinClams error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read TwinClams error output: {error}"))?;
    if output_exceeded || timed_out {
        return Err("TwinClams download exceeded its size or time limit.".to_owned());
    }
    if !status.success() {
        return Err(format!(
            "TwinClams download failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    if bytes.is_empty() {
        return Err("TwinClams returned an empty signature file.".to_owned());
    }
    Ok(bytes)
}

fn read_bounded(
    mut reader: impl Read,
    maximum_size: usize,
    exceeded: Arc<AtomicBool>,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(maximum_size.min(64 * 1024));
    let mut buffer = [0_u8; 16 * 1024];
    let mut overflow = false;
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = maximum_size.saturating_sub(output.len());
        let retained = count.min(remaining);
        output.extend_from_slice(&buffer[..retained]);
        if retained < count {
            overflow = true;
            exceeded.store(true, Ordering::Relaxed);
        }
    }
    Ok((output, overflow))
}

fn validate_content(name: &str, bytes: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("TwinClams file {name} is not valid UTF-8."))?;
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return Err(format!("TwinClams file {name} contains no signatures."));
    }
    let valid = if name.ends_with(".ldb") {
        lines.iter().all(|line| {
            let fields = line.split(';').collect::<Vec<_>>();
            fields.len() >= 4
                && !fields[0].trim().is_empty()
                && !fields[2].trim().is_empty()
                && fields[3..].iter().any(|field| !field.trim().is_empty())
        })
    } else if name.ends_with(".hdb") {
        lines.iter().all(|line| {
            let fields = line.split(':').collect::<Vec<_>>();
            fields.len() >= 3
                && matches!(fields[0].len(), 32 | 40 | 64)
                && fields[0].bytes().all(|byte| byte.is_ascii_hexdigit())
                && !fields[1].is_empty()
                && (fields[1] == "*" || fields[1].bytes().all(|byte| byte.is_ascii_digit()))
                && !fields[2].trim().is_empty()
        })
    } else {
        true
    };
    if !valid {
        return Err(format!(
            "TwinClams file {name} has an unexpected signature format."
        ));
    }
    Ok(())
}

fn validate_database(scanner: &Path, database: &Path) -> Result<(), String> {
    let sample = NamedTempFile::new()
        .map_err(|error| format!("Could not create ClamAV validation file: {error}"))?;
    let mut child = Command::new(scanner)
        .arg(format!("--database={}", database.display()))
        .arg("--no-summary")
        .arg(sample.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start ClamAV signature validation: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("ClamAV validation output was unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("ClamAV validation error output was unavailable.")?;
    let stdout_reader = thread::spawn(move || security::read_capped(stdout));
    let stderr_reader = thread::spawn(move || security::read_capped(stderr));
    let started = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status, false),
            Ok(None) if started.elapsed() < MAX_VALIDATION_TIME => {
                thread::sleep(Duration::from_millis(200));
            }
            Ok(None) => {
                let _ = child.kill();
                break (child.wait().map_err(|error| error.to_string())?, true);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for ClamAV validation: {error}"));
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "ClamAV validation output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV validation output: {error}"))?;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| "ClamAV validation error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV validation errors: {error}"))?;
    if timed_out || stdout_truncated || stderr_truncated || !matches!(status.code(), Some(0 | 1)) {
        let output = format!(
            "{}{}{}",
            String::from_utf8_lossy(&stdout),
            if stderr.is_empty() { "" } else { "\n" },
            String::from_utf8_lossy(&stderr)
        );
        return Err(format!(
            "ClamAV rejected the TwinClams signatures: {}",
            output.trim()
        ));
    }
    Ok(())
}

fn versions_directory() -> Option<PathBuf> {
    platform::managed_clamav_database_directory()
        .map(|directory| directory.join("CommunitySignatures/TwinClams"))
}

fn has_signature_files(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    let mut has_hdb = false;
    let mut has_ldb = false;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
            continue;
        };
        if !matches!(extension, "hdb" | "ldb" | "ign2") {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() == 0 {
            return false;
        }
        has_hdb |= extension == "hdb";
        has_ldb |= extension == "ldb";
    }
    has_hdb && has_ldb
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("Could not save {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("Could not sync {}: {error}", path.display()))
}

fn set_private_directory_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Could not restrict {}: {error}", path.display()))?;
    }
    Ok(())
}

fn unique_name(prefix: &str) -> Result<String, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    Ok(format!("{prefix}-{nanos}-{}", std::process::id()))
}

fn prune_old_versions(root: &Path, active: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut versions = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).ok()?;
            if !metadata.is_dir()
                || metadata.file_type().is_symlink()
                || !entry.file_name().to_string_lossy().starts_with("version-")
            {
                return None;
            }
            Some((entry.file_name(), path))
        })
        .collect::<Vec<_>>();
    versions.sort_by_key(|(name, _)| name.clone());
    let retained = versions
        .iter()
        .rev()
        .take(3)
        .map(|(_, path)| path.clone())
        .collect::<Vec<_>>();
    for (_, path) in versions {
        if path != active && !retained.contains(&path) {
            let _ = fs::remove_dir_all(path);
        }
    }
}
