use crate::{platform, security};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const MAX_UPDATE_TIME: Duration = Duration::from_secs(10 * 60);

pub struct UpdateReport {
    pub database: PathBuf,
    pub output: String,
    pub truncated: bool,
}

pub fn update_official() -> Result<UpdateReport, String> {
    let executable = platform::freshclam_executable()
        .ok_or_else(|| "ClamAV freshclam is unavailable.".to_owned())?;
    let database = platform::managed_clamav_database_directory()
        .ok_or_else(|| "Could not locate a per-user signature directory.".to_owned())?;
    update_with(&executable, &database)
}

fn update_with(executable: &Path, database: &Path) -> Result<UpdateReport, String> {
    fs::create_dir_all(database)
        .map_err(|error| format!("Could not create signature directory: {error}"))?;
    let config_path = database.join(format!(
        "freshclam-{}-{}.conf",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos()
    ));
    let guard = TemporaryConfig(config_path);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut config = options
        .open(&guard.0)
        .map_err(|error| format!("Could not create FreshClam configuration: {error}"))?;
    config
        .write_all(b"DatabaseMirror database.clamav.net\nChecks 1\n")
        .map_err(|error| format!("Could not write FreshClam configuration: {error}"))?;
    config
        .sync_all()
        .map_err(|error| format!("Could not sync FreshClam configuration: {error}"))?;
    drop(config);
    let mut child = Command::new(executable)
        .arg(format!("--config-file={}", guard.0.display()))
        .arg(format!("--datadir={}", database.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start FreshClam: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("FreshClam stdout was unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("FreshClam stderr was unavailable.")?;
    let stdout_reader = std::thread::spawn(move || security::read_capped(stdout));
    let stderr_reader = std::thread::spawn(move || security::read_capped(stderr));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < MAX_UPDATE_TIME => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("FreshClam update exceeded ten minutes.".to_owned());
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for FreshClam: {error}"));
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "FreshClam output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read FreshClam output: {error}"))?;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| "FreshClam error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read FreshClam errors: {error}"))?;
    let output = format!(
        "{}{}{}",
        String::from_utf8_lossy(&stdout),
        if stderr.is_empty() { "" } else { "\n" },
        String::from_utf8_lossy(&stderr)
    );
    if !status.success() {
        return Err(format!("FreshClam update failed: {}", output.trim()));
    }
    if !has_official_database(database) {
        return Err("FreshClam finished, but no official signature database was found.".to_owned());
    }
    Ok(UpdateReport {
        database: database.to_path_buf(),
        output,
        truncated: stdout_truncated || stderr_truncated,
    })
}

fn has_official_database(directory: &Path) -> bool {
    fs::read_dir(directory).ok().is_some_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| {
                    matches!(extension.to_ascii_lowercase().as_str(), "cvd" | "cld")
                })
        })
    })
}

struct TemporaryConfig(PathBuf);

impl Drop for TemporaryConfig {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn updater_uses_managed_directory_and_checks_database() {
        use super::update_with;
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "osxutility-freshclam-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let script = root.join("freshclam");
        fs::write(&script, "#!/bin/sh\ncase \"$2\" in --datadir=*) touch \"${2#--datadir=}/daily.cvd\" ;; *) exit 7 ;; esac\necho 'database updated'\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let database = root.join("database");
        let report = update_with(&script, &database).unwrap();
        assert!(report.output.contains("database updated"));
        assert!(database.join("daily.cvd").exists());
        assert_eq!(fs::read_dir(&database).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
