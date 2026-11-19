use super::{Finding, Report, MAX_FINDINGS};
use std::ffi::CString;
use std::fs::{self, DirEntry, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
const MAX_ATTRIBUTE_BYTES: usize = 4096;
const MAX_ENTRIES: usize = 10_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(10);
const MAX_DEPTH: usize = 2;
const DOWNLOAD_FILE_EXTENSIONS: [&str; 6] = ["app", "dmg", "pkg", "sh", "command", "scpt"];
const QUARANTINE_ATTRIBUTE: &str = "com.apple.quarantine";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let Some(home) = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    else {
        return report;
    };

    let started = Instant::now();
    let now = SystemTime::now();
    let attribute_name = CString::new(QUARANTINE_ATTRIBUTE)
        .expect("the static quarantine attribute name contains no NUL");
    let mut entries_seen = 0usize;
    let mut reached_limit = false;
    let mut incomplete = false;

    for root in [home.join("Downloads"), home.join("Desktop")] {
        if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
            reached_limit = true;
            break;
        }
        let Ok(metadata) = fs::symlink_metadata(&root) else {
            continue;
        };
        if !metadata.is_dir() {
            continue;
        }

        let mut directories = vec![(root, 0usize)];
        while let Some((directory, depth)) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                reached_limit = true;
                break;
            }
            let before = match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() => metadata,
                Ok(_) => continue,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let remaining_entries = MAX_ENTRIES.saturating_sub(entries_seen);
            let (entries, directory_limited) =
                match read_directory_entries(&directory, remaining_entries, started) {
                    Ok(entries) => entries,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
            let after = match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() => metadata,
                _ => {
                    incomplete = true;
                    continue;
                }
            };
            if !same_file(&before, &after) {
                incomplete = true;
                continue;
            }
            reached_limit |= directory_limited;

            for entry in entries {
                if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                    reached_limit = true;
                    break;
                }
                entries_seen = entries_seen.saturating_add(1);
                let path = entry.path();
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                if metadata.is_dir() {
                    if depth + 1 < MAX_DEPTH {
                        directories.push((path, depth + 1));
                    }
                    continue;
                }
                if !metadata.is_file() || depth + 1 > MAX_DEPTH || !recent(&metadata, now) {
                    continue;
                }
                if !is_download_candidate(&path, &metadata) {
                    continue;
                }

                match read_quarantine_attribute(&path, &metadata, &attribute_name, now) {
                    Ok(Some(value)) => add_finding(&mut report, &path, &value),
                    Ok(None) => {}
                    Err(()) => incomplete = true,
                }
            }
        }
    }

    if reached_limit {
        report.truncated = true;
        report.notes.push(
            "The Rust recent-download quarantine scan reached a safety limit; results may be incomplete."
                .to_owned(),
        );
    }
    if incomplete {
        report.truncated = true;
        report.notes.push(
            "Some recent-download quarantine metadata could not be inspected safely.".to_owned(),
        );
    }
    report
}

fn read_directory_entries(
    path: &Path,
    maximum: usize,
    started: Instant,
) -> io::Result<(Vec<DirEntry>, bool)> {
    let mut entries = Vec::new();
    let mut directory = fs::read_dir(path)?;
    loop {
        if entries.len() >= maximum || started.elapsed() >= MAX_SCAN_TIME {
            return Ok((entries, true));
        }
        match directory.next() {
            Some(entry) => entries.push(entry?),
            None => return Ok((entries, false)),
        }
    }
}

fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn recent(metadata: &fs::Metadata, now: SystemTime) -> bool {
    metadata.modified().is_ok_and(|modified| {
        now.duration_since(modified)
            .map(|age| age < MAX_AGE)
            .unwrap_or(true)
    })
}

fn is_download_candidate(path: &Path, metadata: &fs::Metadata) -> bool {
    let named_download = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| DOWNLOAD_FILE_EXTENSIONS.contains(&extension));
    named_download || metadata.permissions().mode() & 0o111 == 0o111
}

fn read_quarantine_attribute(
    path: &Path,
    expected: &fs::Metadata,
    attribute_name: &CString,
    now: SystemTime,
) -> Result<Option<Vec<u8>>, ()> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| ())?;
    let opened = file.metadata().map_err(|_| ())?;
    if !opened.is_file() || !same_file(expected, &opened) {
        return Err(());
    }
    if !recent(&opened, now) || !is_download_candidate(path, &opened) {
        return Ok(None);
    }

    let length = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            attribute_name.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    if length < 0 {
        return if missing_or_unsupported_attribute() {
            Ok(None)
        } else {
            Err(())
        };
    }
    let length = usize::try_from(length).map_err(|_| ())?;
    if length == 0 {
        return Ok(None);
    }
    if length > MAX_ATTRIBUTE_BYTES {
        return Err(());
    }

    let mut value = vec![0u8; length];
    let read = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            attribute_name.as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if read < 0 {
        return if missing_or_unsupported_attribute() {
            Ok(None)
        } else {
            Err(())
        };
    }
    let read = usize::try_from(read).map_err(|_| ())?;
    if read > value.len() {
        return Err(());
    }
    value.truncate(read);
    Ok((!value.is_empty()).then_some(value))
}

fn missing_or_unsupported_attribute() -> bool {
    matches!(
        io::Error::last_os_error().raw_os_error(),
        Some(code)
            if code == libc::ENOATTR
                || code == libc::ENOTSUP
                || code == libc::EOPNOTSUPP
    )
}

fn add_finding(report: &mut Report, path: &Path, value: &[u8]) {
    if report.findings.len() >= MAX_FINDINGS {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    let source = String::from_utf8_lossy(value)
        .rsplit(';')
        .next()
        .filter(|source| !source.trim().is_empty())
        .map(|source| safe_text(source, 256))
        .unwrap_or_else(|| "not recorded".to_owned());
    let path = safe_text(&path.display().to_string(), 1024);
    report.findings.push(Finding {
        category: "Download",
        severity: "info",
        title: "Recently downloaded executable".to_owned(),
        detail: format!("Quarantine metadata source: {source}"),
        path: Some(path),
    });
}

fn safe_text(value: &str, maximum: usize) -> String {
    let normalized = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    super::limited_text(normalized.trim(), maximum)
}
