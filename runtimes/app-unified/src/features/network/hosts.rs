use crate::platform;
use app_core::hosts_update::{
    parse_hosts_source, plan_hosts_update, HostsUpdatePreview, MAX_SOURCE_BYTES,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SOURCE_URL: &str = "https://hosts.gitcdn.top/hosts.txt";
const BLOCK_START: &str = "# fetch-github-hosts begin";
const BLOCK_END: &str = "# fetch-github-hosts end";

pub fn preview() -> Result<HostsUpdatePreview, String> {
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
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::hosts_update::HostsUpdateProvider;
        app_platform_windows::WindowsHostsUpdater
            .apply(preview, &CancellationToken::default())
            .map(|outcome| outcome.message)
            .map_err(|error| error.to_string())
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
    if output.stdout.len() > MAX_SOURCE_BYTES {
        return Err("Hosts source exceeds 1 MiB.".to_owned());
    }
    let source = std::str::from_utf8(&output.stdout)
        .map_err(|_| "Hosts source is not valid UTF-8.".to_owned())?;
    let body = extract_source_block(source)?;
    let entries = parse_hosts_source(body.as_bytes(), &body).map_err(|error| error.to_string())?;
    let path = Path::new("/etc/hosts");
    let original = read_hosts(path)?;
    let current = std::str::from_utf8(&original)
        .map_err(|_| "Current Hosts file is not valid UTF-8.".to_owned())?;
    let plan = plan_hosts_update(current, &entries).map_err(|error| error.to_string())?;
    let result_bytes = plan.result_text.into_bytes();
    if result_bytes.len() > MAX_SOURCE_BYTES {
        return Err("Updated Hosts file would exceed 1 MiB.".to_owned());
    }
    Ok(HostsUpdatePreview {
        source_label: "GitHub hosts".to_owned(),
        hosts_path: path.display().to_string(),
        original_hash: hash(&original),
        result_hash: hash(&result_bytes),
        source_hash: hash(&output.stdout),
        source_entries: entries,
        result_bytes,
        applied: plan.applied,
        conflicts: plan.conflicts,
        replaced: plan.replaced,
    })
}

#[cfg(not(windows))]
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

#[cfg(not(windows))]
fn read_hosts(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES as u64 {
        return Err("Hosts path is not a regular file of at most 1 MiB.".to_owned());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err("Hosts file exceeds 1 MiB.".to_owned());
    }
    Ok(bytes)
}

#[cfg(not(windows))]
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn apply_unix(preview: &HostsUpdatePreview) -> Result<String, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    #[cfg(target_os = "linux")]
    let helper = platform::pkexec_executable()
        .ok_or_else(|| "pkexec is required for Linux Hosts writes.".to_owned())?;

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
    let home = std::env::var_os("HOME").ok_or_else(|| "Home directory unavailable.".to_owned())?;
    let backup_dir = if cfg!(target_os = "macos") {
        PathBuf::from(home).join("Library/Application Support/OSXUtility/backups/hosts")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(home).join(".local/share"))
            .join("osxutility/backups/hosts")
    };
    fs::create_dir_all(&backup_dir)
        .map_err(|error| format!("Could not create Hosts backup directory: {error}"))?;
    let unique = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos()
    );
    let backup = backup_dir.join(format!("hosts-{unique}.bak"));
    let stage = backup_dir.join(format!(".hosts-{unique}.stage"));
    let create_private = |path: &Path, bytes: &[u8]| -> Result<(), String> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("Could not write {}: {error}", path.display()))
    };
    create_private(&backup, &original)?;
    create_private(&stage, &preview.result_bytes)?;
    #[cfg(target_os = "macos")]
    let execution = {
        let command = macos_write_command(&stage, &preview.original_hash, &preview.result_hash);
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
        let command = linux_write_command(&stage, &preview.original_hash, &preview.result_hash);
        Command::new(helper)
            .args(["/bin/sh", "-c", &command])
            .output()
    };
    let _ = fs::remove_file(&stage);
    let output =
        execution.map_err(|error| format!("Could not request administrator access: {error}"))?;
    let actual = read_hosts(hosts_path)?;
    if hash(&actual) != preview.result_hash {
        return Err(format!(
            "Hosts write did not complete. {} Backup: {}",
            String::from_utf8_lossy(&output.stderr).trim(),
            backup.display()
        ));
    }
    if !output.status.success() || !String::from_utf8_lossy(&output.stdout).contains("DNS_OK") {
        return Ok(format!(
            "Hosts updated, but DNS refresh may have failed. Backup: {}",
            backup.display()
        ));
    }
    Ok(format!(
        "Hosts updated and DNS refreshed. Backup: {}",
        backup.display()
    ))
}

#[cfg(target_os = "macos")]
fn macos_write_command(stage: &Path, original_hash: &str, result_hash: &str) -> String {
    format!(
        "set -eu; test \"$(/usr/bin/shasum -a 256 /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; test \"$(/usr/bin/shasum -a 256 {} | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; tmp=$(/usr/bin/mktemp /etc/hosts.osxutility.XXXXXXXX); trap '/bin/rm -f \"$tmp\"' EXIT; /bin/cp -p /etc/hosts \"$tmp\"; /bin/cat {} > \"$tmp\"; /bin/mv -f \"$tmp\" /etc/hosts; trap - EXIT; if /usr/bin/dscacheutil -flushcache && /usr/bin/killall -HUP mDNSResponder; then echo DNS_OK; else echo DNS_FAILED; fi",
        shell_quote(&stage.to_string_lossy()),
        shell_quote(&stage.to_string_lossy())
    )
}

#[cfg(any(target_os = "linux", all(test, not(windows))))]
fn linux_write_command(stage: &Path, original_hash: &str, result_hash: &str) -> String {
    format!(
        "set -eu; test \"$(/usr/bin/sha256sum /etc/hosts | /usr/bin/awk '{{print $1}}')\" = '{original_hash}'; test \"$(/usr/bin/sha256sum {} | /usr/bin/awk '{{print $1}}')\" = '{result_hash}'; tmp=$(/usr/bin/mktemp /etc/hosts.osxutility.XXXXXXXX); trap '/bin/rm -f \"$tmp\"' EXIT; /bin/cp -p /etc/hosts \"$tmp\"; /bin/cat {} > \"$tmp\"; /bin/mv -f \"$tmp\" /etc/hosts; trap - EXIT; if command -v resolvectl >/dev/null 2>&1; then if resolvectl flush-caches; then echo DNS_OK; else echo DNS_FAILED; fi; elif command -v systemd-resolve >/dev/null 2>&1; then if systemd-resolve --flush-caches; then echo DNS_OK; else echo DNS_FAILED; fi; else echo DNS_UNAVAILABLE; fi",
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
