use crate::gui_e2e::sandbox;
#[cfg(not(windows))]
use crate::platform;
use app_core::hosts_update::HostsUpdatePreview;
use app_core::hosts_update::{parse_hosts_source, plan_hosts_update, MAX_SOURCE_BYTES};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

#[path = "hosts_backups.rs"]
pub(crate) mod backups;
#[path = "isolated_hosts.rs"]
mod isolated;
use app_core::hosts_backup::{self, Kind};

pub const SOURCE_URL: &str = "https://hosts.gitcdn.top/hosts.txt";
const WRITTEN_START: &str = "# AntiDefender Hosts begin";
const WRITTEN_END: &str = "# AntiDefender Hosts end";
const BLOCK_START: &str = "# fetch-github-hosts begin";
const BLOCK_END: &str = "# fetch-github-hosts end";
#[cfg(target_os = "macos")]
const LEGACY_MACOS_PREFERENCES_DOMAIN: &str = "com.yumore.OSXUtility";
#[cfg(target_os = "macos")]
const LEGACY_MACOS_FINGERPRINT_KEY: &str = "OSXHosts.managedBlockSHA256";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegrityStatus {
    NotManaged,
    InvalidMarkers,
    MissingFingerprint,
    Intact,
    Changed,
}

impl IntegrityStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotManaged => "No OSXUtility-managed block",
            Self::InvalidMarkers => "Managed block markers are invalid",
            Self::MissingFingerprint => "No saved block fingerprint",
            Self::Intact => "Managed block matches a saved fingerprint",
            Self::Changed => "Managed block differs from the saved fingerprint",
        }
    }
}

#[derive(Clone, Debug)]
pub struct IntegrityReport {
    pub status: IntegrityStatus,
    pub saved_references: usize,
    pub hosts_path: String,
}

enum ManagedBlockFingerprint {
    Missing,
    Invalid,
    Present(String),
}

pub fn inspect_integrity() -> Result<IntegrityReport, String> {
    let (hosts_path, original) = if let Some(root) = sandbox::root() {
        let path = sandbox::directory(root)?.join("hosts");
        (path.display().to_string(), read_hosts(&path)?)
    } else {
        read_current_hosts()?
    };
    let block_fingerprint = match managed_block_fingerprint(&original)? {
        ManagedBlockFingerprint::Missing => {
            return Ok(IntegrityReport {
                status: IntegrityStatus::NotManaged,
                saved_references: 0,
                hosts_path,
            });
        }
        ManagedBlockFingerprint::Invalid => {
            return Ok(IntegrityReport {
                status: IntegrityStatus::InvalidMarkers,
                saved_references: 0,
                hosts_path,
            });
        }
        ManagedBlockFingerprint::Present(fingerprint) => fingerprint,
    };
    let saved = saved_fingerprints()?;
    let status = if saved.is_empty() {
        IntegrityStatus::MissingFingerprint
    } else if saved.iter().any(|saved| saved == &block_fingerprint) {
        IntegrityStatus::Intact
    } else {
        IntegrityStatus::Changed
    };
    Ok(IntegrityReport {
        status,
        saved_references: saved.len(),
        hosts_path,
    })
}

#[cfg(not(windows))]
fn read_current_hosts() -> Result<(String, Vec<u8>), String> {
    let path = Path::new("/etc/hosts");
    Ok((path.display().to_string(), read_hosts(path)?))
}

#[cfg(windows)]
fn read_current_hosts() -> Result<(String, Vec<u8>), String> {
    app_platform_windows::read_local_hosts_file()
        .map(|(path, contents)| (path, contents.into_bytes()))
        .map_err(|error| error.to_string())
}

pub fn preview() -> Result<HostsUpdatePreview, String> {
    if let Some(root) = sandbox::root() {
        return isolated::preview(&sandbox::directory(root)?);
    }
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::hosts_update::HostsUpdateProvider;
        app_platform_windows::WindowsHostsUpdater
            .preview("GitHub hosts", SOURCE_URL, &CancellationToken::default())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        preview_unix()
    }
}

pub fn apply(preview: &HostsUpdatePreview) -> Result<String, String> {
    if let Some(root) = sandbox::root() {
        let dir = sandbox::directory(root)?;
        let current = read_hosts(&dir.join("hosts"))?;
        if isolated::preview(&dir)? != *preview || hash(&current) != preview.original_hash {
            return Err("isolated Hosts preview changed".into());
        }
        return commit(&current, &preview.result_bytes, Kind::Update);
    }
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::hosts_update::HostsUpdateProvider;
        let outcome = app_platform_windows::WindowsHostsUpdater
            .apply(preview, &CancellationToken::default())
            .map_err(|error| error.to_string())?;
        let fingerprint_notice = match app_platform_windows::read_local_hosts_file() {
            Ok((_, contents)) => persist_managed_block_fingerprint(contents.as_bytes())
                .err()
                .map(|error| format!(" Could not save the managed block fingerprint: {error}."))
                .unwrap_or_default(),
            Err(error) => format!(
                " Hosts were updated, but their managed-block fingerprint could not be read: {error}."
            ),
        };
        Ok(format!("{}{fingerprint_notice}", outcome.message))
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        apply_unix(preview)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = preview;
        Err("Hosts writes are unavailable on this platform.".to_owned())
    }
}

#[cfg(not(windows))]
fn preview_unix() -> Result<HostsUpdatePreview, String> {
    let executable = platform::curl_executable()
        .ok_or_else(|| "curl is required to download Hosts mappings.".to_owned())?;
    let output = Command::new(executable)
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
            "30",
            "--max-filesize",
            "1000000",
            SOURCE_URL,
        ])
        .output()
        .map_err(|error| format!("Could not download Hosts source: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Hosts download failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let path = Path::new("/etc/hosts");
    preview_bytes(path, &read_hosts(path)?, &output.stdout)
}

fn preview_bytes(
    path: &Path,
    original: &[u8],
    source_bytes: &[u8],
) -> Result<HostsUpdatePreview, String> {
    if source_bytes.len() > MAX_SOURCE_BYTES {
        return Err("Hosts source exceeds 1 MiB.".to_owned());
    }
    let source = std::str::from_utf8(source_bytes)
        .map_err(|_| "Hosts source is not valid UTF-8.".to_owned())?;
    let body = extract_source_block(source)?;
    let entries = parse_hosts_source(body.as_bytes(), &body).map_err(|error| error.to_string())?;
    let current = std::str::from_utf8(original)
        .map_err(|_| "Current Hosts file is not valid UTF-8.".to_owned())?;
    let plan = plan_hosts_update(current, &entries).map_err(|error| error.to_string())?;
    let result_bytes = plan.result_text.into_bytes();
    if result_bytes.len() > MAX_SOURCE_BYTES {
        return Err("Updated Hosts file would exceed 1 MiB.".to_owned());
    }
    Ok(HostsUpdatePreview {
        source_label: "GitHub hosts".to_owned(),
        hosts_path: path.display().to_string(),
        original_hash: hash(original),
        result_hash: hash(&result_bytes),
        source_hash: hash(source_bytes),
        source_entries: entries,
        result_bytes,
        applied: plan.applied,
        conflicts: plan.conflicts,
        replaced: plan.replaced,
    })
}

fn extract_source_block(source: &str) -> Result<String, String> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let starts: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == BLOCK_START)
        .collect();
    let ends: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == BLOCK_END)
        .collect();
    if starts.len() != 1 || ends.len() != 1 || starts[0].0 >= ends[0].0 {
        return Err("Hosts source has missing or duplicate managed block markers.".to_owned());
    }
    if lines[..starts[0].0]
        .iter()
        .chain(lines[ends[0].0 + 1..].iter())
        .any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
    {
        return Err("Hosts source contains mappings outside the managed block.".to_owned());
    }
    Ok(lines[starts[0].0 + 1..ends[0].0].join("\n"))
}

fn read_hosts(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES as u64 {
        return Err("Hosts path is not a regular file of at most 1 MiB.".to_owned());
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_SOURCE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err("Hosts file exceeds 1 MiB.".to_owned());
    }
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn managed_block_fingerprint(bytes: &[u8]) -> Result<ManagedBlockFingerprint, String> {
    let content =
        std::str::from_utf8(bytes).map_err(|_| "Hosts file is not valid UTF-8.".to_owned())?;
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let lines = normalized.split('\n').collect::<Vec<_>>();
    let starts = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| matches!(*line, BLOCK_START | WRITTEN_START).then_some(index))
        .collect::<Vec<_>>();
    let ends = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| matches!(*line, BLOCK_END | WRITTEN_END).then_some(index))
        .collect::<Vec<_>>();
    if starts.is_empty() && ends.is_empty() {
        return Ok(ManagedBlockFingerprint::Missing);
    }
    if starts.len() != 1
        || ends.len() != 1
        || starts[0] >= ends[0]
        || !matches!(
            (lines[starts[0]], lines[ends[0]]),
            (BLOCK_START, BLOCK_END) | (WRITTEN_START, WRITTEN_END)
        )
    {
        return Ok(ManagedBlockFingerprint::Invalid);
    }
    let block = lines[starts[0]..=ends[0]].join("\n");
    Ok(ManagedBlockFingerprint::Present(hash(block.as_bytes())))
}

fn saved_fingerprints() -> Result<Vec<String>, String> {
    let path = fingerprint_state_path()?;
    let mut fingerprints = Vec::new();
    let has_rust_fingerprint = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= 128 => {
            let value = fs::read_to_string(&path)
                .map_err(|error| format!("Could not read Hosts integrity state: {error}"))?;
            if !valid_fingerprint(value.trim()) {
                return Err("Saved Hosts integrity fingerprint is invalid.".to_owned());
            }
            fingerprints.push(value.trim().to_ascii_lowercase());
            true
        }
        Ok(_) => return Err("Hosts integrity state is not a small regular file.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(format!("Could not inspect Hosts integrity state: {error}")),
    };
    #[cfg(target_os = "macos")]
    if !has_rust_fingerprint && sandbox::root().is_none() {
        if let Some(legacy) = legacy_macos_fingerprint() {
            fingerprints.push(legacy);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = has_rust_fingerprint;
    Ok(fingerprints)
}

fn persist_managed_block_fingerprint(bytes: &[u8]) -> Result<(), String> {
    match managed_block_fingerprint(bytes)? {
        ManagedBlockFingerprint::Present(fingerprint) => {
            let path = fingerprint_state_path()?;
            let parent = path
                .parent()
                .ok_or_else(|| "Hosts integrity state directory is unavailable.".to_owned())?;
            fs::create_dir_all(parent).map_err(|error| {
                format!("Could not create Hosts integrity state directory: {error}")
            })?;
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| error.to_string())?
                .as_nanos();
            let staging = parent.join(format!(
                ".hosts-fingerprint-{}-{nonce}.tmp",
                std::process::id()
            ));
            let result = (|| {
                use std::io::Write;
                let mut options = fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut file = options
                    .open(&staging)
                    .map_err(|error| format!("Could not create Hosts integrity state: {error}"))?;
                file.write_all(fingerprint.as_bytes())
                    .and_then(|_| file.sync_all())
                    .map_err(|error| format!("Could not write Hosts integrity state: {error}"))?;
                fs::rename(&staging, &path)
                    .map_err(|error| format!("Could not activate Hosts integrity state: {error}"))
            })();
            if result.is_err() {
                let _ = fs::remove_file(staging);
            }
            result
        }
        ManagedBlockFingerprint::Missing => {
            let path = fingerprint_state_path()?;
            match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(format!("Could not clear Hosts integrity state: {error}")),
            }
        }
        ManagedBlockFingerprint::Invalid => {
            Err("Updated Hosts file has invalid managed block markers.".to_owned())
        }
    }
}

fn fingerprint_state_path() -> Result<PathBuf, String> {
    if let Some(root) = sandbox::root() {
        return Ok(sandbox::directory(root)?.join("fingerprint"));
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").ok_or("Home directory unavailable.")?;
        return Ok(PathBuf::from(home)
            .join("Library/Application Support/OSXUtility/hosts-managed-block.sha256"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
            if PathBuf::from(&config).is_absolute() {
                return Ok(PathBuf::from(config).join("osxutility/hosts-managed-block.sha256"));
            }
        }
        let home = std::env::var_os("HOME").ok_or("Home directory unavailable.")?;
        return Ok(PathBuf::from(home).join(".config/osxutility/hosts-managed-block.sha256"));
    }
    #[cfg(windows)]
    {
        let app_data = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("User config directory unavailable.")?;
        return Ok(app_data.join("OSXUtility/hosts-managed-block.sha256"));
    }
    #[allow(unreachable_code)]
    Err("Hosts integrity state is unavailable on this platform.".to_owned())
}

fn valid_fingerprint(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(target_os = "macos")]
fn legacy_macos_fingerprint() -> Option<String> {
    let output = Command::new("/usr/bin/defaults")
        .args([
            "read",
            LEGACY_MACOS_PREFERENCES_DOMAIN,
            LEGACY_MACOS_FINGERPRINT_KEY,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    valid_fingerprint(value).then(|| value.to_ascii_lowercase())
}

fn create_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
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
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn apply_unix(preview: &HostsUpdatePreview) -> Result<String, String> {
    let hosts_path = Path::new("/etc/hosts");
    if preview.hosts_path != hosts_path.to_string_lossy() {
        return Err("Hosts path changed; generate a new preview.".to_owned());
    }
    let original = read_hosts(hosts_path)?;
    if hash(&original) != preview.original_hash
        || hash(&preview.result_bytes) != preview.result_hash
    {
        return Err("Hosts content changed since preview; generate a new preview.".to_owned());
    }
    let current = std::str::from_utf8(&original)
        .map_err(|_| "Current Hosts file is not valid UTF-8.".to_owned())?;
    let plan =
        plan_hosts_update(current, &preview.source_entries).map_err(|error| error.to_string())?;
    if plan.result_text.as_bytes() != preview.result_bytes
        || plan.applied != preview.applied
        || plan.conflicts != preview.conflicts
        || plan.replaced != preview.replaced
    {
        return Err("Hosts preview no longer matches its source mappings.".to_owned());
    }
    commit(&original, &preview.result_bytes, Kind::Update)
}

// Both updates and restores take a verified recovery snapshot before replacing the target.
// Windows production uses ReplaceFileW and the native provider's attribute rollback.
fn commit(original: &[u8], result: &[u8], kind: Kind) -> Result<String, String> {
    let backup = hosts_backup::save(&backups::directory()?, kind, original)?;
    if let Some(root) = sandbox::root() {
        isolated::replace(&sandbox::directory(root)?, original, result)?;
        persist_managed_block_fingerprint(result)?;
        return Ok(format!(
            "Isolated Hosts verified. Backup: {}",
            backup.display()
        ));
    }
    #[cfg(unix)]
    {
        commit_unix(original, result, &backup)
    }
    #[cfg(windows)]
    {
        Err("Expected Windows native Hosts writer".into())
    }
}

#[cfg(unix)]
fn commit_unix(original: &[u8], result: &[u8], backup: &Path) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    let helper = platform::pkexec_executable()
        .ok_or_else(|| "pkexec is required for Linux Hosts writes.".to_owned())?;
    let hosts_path = Path::new("/etc/hosts");
    let original_hash = hash(original);
    let result_hash = hash(result);
    let stage = backup.with_extension("stage");
    create_private(&stage, result)?;
    #[cfg(target_os = "macos")]
    let execution = {
        let command = macos_write_command(&stage, &original_hash, &result_hash);
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            applescript_escape(&command)
        );
        Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
    };
    #[cfg(target_os = "linux")]
    let execution = {
        let command = linux_write_command(&stage, &original_hash, &result_hash);
        Command::new(helper)
            .args(["/bin/sh", "-c", &command])
            .output()
    };
    let _ = fs::remove_file(&stage);
    let output =
        execution.map_err(|error| format!("Could not request administrator access: {error}"))?;
    let actual = read_hosts(hosts_path)?;
    if hash(&actual) != result_hash {
        return Err(format!(
            "Hosts write did not complete. {} Backup: {}",
            String::from_utf8_lossy(&output.stderr).trim(),
            backup.display()
        ));
    }
    let fingerprint_notice = persist_managed_block_fingerprint(&actual)
        .err()
        .map(|error| format!("Could not save the managed block fingerprint: {error}. "))
        .unwrap_or_default();
    if !output.status.success() || !String::from_utf8_lossy(&output.stdout).contains("DNS_OK") {
        return Ok(format!(
            "Hosts updated, but DNS refresh may have failed. {fingerprint_notice}Backup: {}",
            backup.display()
        ));
    }
    Ok(format!(
        "Hosts updated and DNS refreshed. {fingerprint_notice}Backup: {}",
        backup.display()
    ))
}

#[cfg(target_os = "macos")]
fn macos_write_command(stage: &Path, original_hash: &str, result_hash: &str) -> String {
    format!(
        "set -eu; test ! -L /etc/hosts; test \"$(/usr/bin/shasum -a 256 /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; test \"$(/usr/bin/shasum -a 256 {} | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; tmp=$(/usr/bin/mktemp /etc/hosts.osxutility.XXXXXXXX); trap '/bin/rm -f \"$tmp\"' EXIT; /bin/cp -p /etc/hosts \"$tmp\"; /bin/cat {} > \"$tmp\"; test \"$(/usr/bin/shasum -a 256 \"$tmp\" | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; test ! -L /etc/hosts; test \"$(/usr/bin/shasum -a 256 /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; /bin/mv -f \"$tmp\" /etc/hosts; trap - EXIT; if /usr/bin/dscacheutil -flushcache && /usr/bin/killall -HUP mDNSResponder; then echo DNS_OK; else echo DNS_FAILED; fi",
        shell_quote(&stage.to_string_lossy()),
        shell_quote(&stage.to_string_lossy())
    )
}

#[cfg(any(target_os = "linux", all(test, not(windows))))]
fn linux_write_command(stage: &Path, original_hash: &str, result_hash: &str) -> String {
    format!(
        "set -eu; test ! -L /etc/hosts; test \"$(/usr/bin/sha256sum /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; test \"$(/usr/bin/sha256sum {} | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; tmp=$(/usr/bin/mktemp /etc/hosts.osxutility.XXXXXXXX); trap '/bin/rm -f \"$tmp\"' EXIT; /bin/cp -p /etc/hosts \"$tmp\"; /bin/cat {} > \"$tmp\"; test \"$(/usr/bin/sha256sum \"$tmp\" | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; test ! -L /etc/hosts; test \"$(/usr/bin/sha256sum /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; /bin/mv -f \"$tmp\" /etc/hosts; trap - EXIT; if command -v resolvectl >/dev/null 2>&1; then if resolvectl flush-caches; then echo DNS_OK; else echo DNS_FAILED; fi; elif command -v systemd-resolve >/dev/null 2>&1; then if systemd-resolve --flush-caches; then echo DNS_OK; else echo DNS_FAILED; fi; else echo DNS_UNAVAILABLE; fi",
        shell_quote(&stage.to_string_lossy()),
        shell_quote(&stage.to_string_lossy())
    )
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn applescript_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprint_accepts_updater_and_legacy_blocks_but_not_mixed_markers() {
        use super::{managed_block_fingerprint, ManagedBlockFingerprint::*};
        use app_core::hosts_update::{plan_hosts_update, HostsMapping};
        let entry = HostsMapping {
            address: "192.0.2.1".into(),
            hostname: "demo.test".into(),
        };
        let output = plan_hosts_update("", &[entry]).unwrap().result_text;
        let legacy = output.replace("AntiDefender Hosts", "fetch-github-hosts");
        for text in [&output, &legacy] {
            let Present(value) = managed_block_fingerprint(text.as_bytes()).unwrap() else {
                panic!()
            };
            assert!(
                matches!(managed_block_fingerprint(text.replace("\r\n", "\n").as_bytes()).unwrap(), Present(other) if other == value)
            );
        }
        for invalid in [
            output.replacen("AntiDefender Hosts", "fetch-github-hosts", 1),
            output + &legacy,
        ] {
            assert!(matches!(
                managed_block_fingerprint(invalid.as_bytes()).unwrap(),
                Invalid
            ));
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn rejects_missing_duplicate_and_outside_source_blocks() {
        use super::extract_source_block;
        assert_eq!(
            extract_source_block(
                "# fetch-github-hosts begin\n192.0.2.1 example.com\n# fetch-github-hosts end"
            )
            .unwrap(),
            "192.0.2.1 example.com"
        );
        assert!(extract_source_block("192.0.2.1 example.com").is_err());
        assert!(extract_source_block("# fetch-github-hosts begin\n192.0.2.1 a.test\n# fetch-github-hosts end\n# fetch-github-hosts end").is_err());
        assert!(extract_source_block("192.0.2.2 outside.test\n# fetch-github-hosts begin\n192.0.2.1 a.test\n# fetch-github-hosts end").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn privileged_command_quotes_staging_path() {
        use super::{macos_write_command, shell_quote};
        use std::path::Path;
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        let command = macos_write_command(Path::new("/tmp/a'b"), &"0".repeat(64), &"1".repeat(64));
        assert!(command.contains("'/tmp/a'\\''b'"));
        assert!(command.contains("shasum -a 256 /etc/hosts"));
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_command_checks_source_before_replace() {
        use super::linux_write_command;
        use std::path::Path;
        let command = linux_write_command(Path::new("/tmp/a'b"), &"0".repeat(64), &"1".repeat(64));
        assert!(command.contains("'/tmp/a'\\''b'"));
        assert!(command.contains("sha256sum /etc/hosts"));
        assert!(command.contains("resolvectl flush-caches"));
    }
}
