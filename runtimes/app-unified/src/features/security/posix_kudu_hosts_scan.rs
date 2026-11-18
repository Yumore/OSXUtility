use app_core::cancellation::CancellationToken;
use app_core::malware_actions::MalwareSeverity;
use app_core::malware_scan_core::{MalwareAdvisoryCategory, MalwareScanAdvisory};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::net::IpAddr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

const HOSTS_PATH: &str = "/etc/hosts";
const MAX_HOSTS_FILE_BYTES: u64 = 1024 * 1024;
const MAX_HOSTS_LINE_BYTES: usize = 8 * 1024;
const MAX_HOSTS_LINES: usize = 20_000;
const MAX_HOSTS_ADVISORIES: usize = 256;
const MAX_HOSTS_TARGET_BYTES: usize = 128;
const MAX_HOSTS_NAME_BYTES: usize = 253;
const HOSTS_PROTECTED_DOMAINS: &[&str] = &[
    "google.com",
    "www.google.com",
    "microsoft.com",
    "www.microsoft.com",
    "windowsupdate.com",
    "update.microsoft.com",
    "login.microsoftonline.com",
    "login.live.com",
    "apple.com",
    "www.apple.com",
    "icloud.com",
    "facebook.com",
    "www.facebook.com",
    "amazon.com",
    "www.amazon.com",
    "paypal.com",
    "www.paypal.com",
    "chase.com",
    "www.chase.com",
    "bankofamerica.com",
    "www.bankofamerica.com",
    "wellsfargo.com",
    "github.com",
    "virustotal.com",
    "malwarebytes.com",
    "norton.com",
    "avast.com",
    "avg.com",
    "kaspersky.com",
];
const SAFE_HOSTS_IPS: &[&str] = &[
    "127.0.0.1",
    "::1",
    "0.0.0.0",
    "255.255.255.255",
    "localhost",
    "broadcasthost",
    "fe00::0",
    "ff00::0",
    "ff02::1",
    "ff02::2",
    "ff02::3",
];

#[derive(Debug, Default)]
pub(super) struct HostsScanOutcome {
    pub(super) advisories: Vec<MalwareScanAdvisory>,
    pub(super) warnings: Vec<&'static str>,
    pub(super) lines_scanned: usize,
    pub(super) complete: bool,
}

pub(super) fn scan(cancellation: &CancellationToken) -> Result<HostsScanOutcome, String> {
    if cancellation.is_cancelled() {
        return Err("POSIX hosts integrity scan cancelled.".to_owned());
    }
    let bytes = match read_hosts_file() {
        Ok(bytes) => bytes,
        Err(_) => {
            let mut outcome = HostsScanOutcome::default();
            mark_incomplete(&mut outcome);
            return Ok(outcome);
        }
    };
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text),
        Err(_) => {
            let mut outcome = HostsScanOutcome::default();
            mark_incomplete(&mut outcome);
            return Ok(outcome);
        }
    };

    let mut outcome = HostsScanOutcome {
        complete: true,
        ..HostsScanOutcome::default()
    };
    'lines: for (line_index, line) in text.lines().enumerate() {
        if cancellation.is_cancelled() {
            return Err("POSIX hosts integrity scan cancelled.".to_owned());
        }
        if line_index >= MAX_HOSTS_LINES {
            mark_incomplete(&mut outcome);
            break;
        }
        outcome.lines_scanned = outcome.lines_scanned.saturating_add(1);
        if line.len() > MAX_HOSTS_LINE_BYTES
            || line
                .chars()
                .any(|character| character.is_control() && character != '\t')
        {
            mark_incomplete(&mut outcome);
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(target) = parts.next() else {
            continue;
        };
        if target.len() > MAX_HOSTS_TARGET_BYTES || !target.is_ascii() {
            mark_incomplete(&mut outcome);
            continue;
        }
        if SAFE_HOSTS_IPS.contains(&target) {
            continue;
        }
        if target.parse::<IpAddr>().is_err() {
            mark_incomplete(&mut outcome);
        }
        for hostname in parts {
            if hostname.starts_with('#') {
                break;
            }
            if hostname.len() > MAX_HOSTS_NAME_BYTES || !is_well_formed_hosts_name(hostname) {
                mark_incomplete(&mut outcome);
                continue;
            }
            let domain = hostname.to_ascii_lowercase();
            if !HOSTS_PROTECTED_DOMAINS.contains(&domain.as_str()) {
                continue;
            }
            if outcome.advisories.len() >= MAX_HOSTS_ADVISORIES {
                mark_incomplete(&mut outcome);
                break 'lines;
            }
            let advisory_number = outcome.advisories.len() + 1;
            outcome.advisories.push(MalwareScanAdvisory {
                id: format!("posix-hosts-redirect-{advisory_number:04}"),
                category: MalwareAdvisoryCategory::SystemIntegrity,
                detection_name: "SystemTamper.HostsRedirect".to_owned(),
                severity: MalwareSeverity::Critical,
                location: "posix_kudu_hosts_location".to_owned(),
                details: format!("{domain} → {target}"),
            });
        }
    }
    Ok(outcome)
}

fn mark_incomplete(outcome: &mut HostsScanOutcome) {
    outcome.complete = false;
    if !outcome
        .warnings
        .contains(&"posix_kudu_hosts_scan_incomplete")
    {
        outcome.warnings.push("posix_kudu_hosts_scan_incomplete");
    }
}

fn is_well_formed_hosts_name(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_HOSTS_NAME_BYTES || !value.is_ascii() {
        return false;
    }
    let name = value.strip_suffix('.').unwrap_or(value);
    !name.is_empty()
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && label
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric())
                && label
                    .bytes()
                    .next_back()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric())
        })
}

fn read_hosts_file() -> Result<Vec<u8>, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(HOSTS_PATH)
        .map_err(|error| error.to_string())?;
    let before = file.metadata().map_err(|error| error.to_string())?;
    if !before.is_file() || before.len() > MAX_HOSTS_FILE_BYTES {
        return Err("POSIX hosts file is not a bounded regular file.".to_owned());
    }
    let identity = (before.dev(), before.ino());
    let mut bytes = Vec::with_capacity(before.len().min(MAX_HOSTS_FILE_BYTES) as usize);
    {
        let mut reader = (&mut file).take(MAX_HOSTS_FILE_BYTES.saturating_add(1));
        reader
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
    }
    let after = file.metadata().map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_HOSTS_FILE_BYTES
        || identity != (after.dev(), after.ino())
        || before.len() != after.len()
        || modified(&before) != modified(&after)
    {
        return Err("POSIX hosts file changed or exceeded its read bound.".to_owned());
    }
    Ok(bytes)
}

fn modified(metadata: &fs::Metadata) -> (i64, i64) {
    (metadata.mtime(), metadata.mtime_nsec())
}
