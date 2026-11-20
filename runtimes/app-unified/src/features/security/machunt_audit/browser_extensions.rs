use super::{CheckOutcome, CheckStatus, Report};
use std::fs::{self, DirEntry, OpenOptions, ReadDir};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_SCAN_TIME: Duration = Duration::from_secs(5);
const MAX_DIRECTORY_ENTRIES: usize = 4_000;
const MAX_EXTENSION_ITEMS: usize = 200;
const MAX_MANIFEST_BYTES: u64 = 128 * 1024;
const MAX_NOTE_CHARS: usize = 512;
const CHROMIUM_ROOTS: [(&str, &str); 3] = [
    ("Chrome", "Library/Application Support/Google/Chrome"),
    (
        "Brave",
        "Library/Application Support/BraveSoftware/Brave-Browser",
    ),
    (
        "Microsoft Edge",
        "Library/Application Support/Microsoft Edge",
    ),
];

pub(super) fn scan() -> Report {
    let mut scanner = Scanner::default();
    let Some(home) = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
    else {
        scanner.incomplete = true;
        scanner.report.notes.push(
            "The current home directory is unavailable; browser extension scanning was skipped."
                .to_owned(),
        );
        return scanner.finish();
    };
    if !home.is_dir() {
        scanner.incomplete = true;
        scanner.report.notes.push(
            "The current home directory is unavailable; browser extension scanning was skipped."
                .to_owned(),
        );
        return scanner.finish();
    }

    scan_safari(&home.join("Library/Safari/Extensions"), &mut scanner);
    for (browser, relative_root) in CHROMIUM_ROOTS {
        if scanner.stopped() {
            break;
        }
        scan_chromium(&home.join(relative_root), browser, &mut scanner);
    }

    scanner.finish()
}

#[derive(Default)]
struct Scanner {
    report: Report,
    started: Option<Instant>,
    entries_seen: usize,
    extensions_seen: usize,
    incomplete: bool,
    limit_reached: bool,
}

impl Scanner {
    fn started(&mut self) -> Instant {
        *self.started.get_or_insert_with(Instant::now)
    }

    fn stopped(&mut self) -> bool {
        if self.entries_seen >= MAX_DIRECTORY_ENTRIES || self.extensions_seen >= MAX_EXTENSION_ITEMS
        {
            self.limit_reached = true;
        }
        self.limit_reached
            || self
                .started
                .is_some_and(|started| started.elapsed() >= MAX_SCAN_TIME)
    }

    fn directory_entries(&mut self, path: &Path) -> Option<Vec<DirEntry>> {
        if self.stopped() {
            return None;
        }
        let before = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
            Ok(_) => {
                self.incomplete = true;
                return None;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {
                self.incomplete = true;
                return None;
            }
        };
        let mut directory = match fs::read_dir(path) {
            Ok(directory) => directory,
            Err(_) => {
                self.incomplete = true;
                return None;
            }
        };
        let entries = self.collect_entries(&mut directory);
        let after = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
            _ => {
                self.incomplete = true;
                return None;
            }
        };
        if !same_file(&before, &after) {
            self.incomplete = true;
            return None;
        }
        Some(entries)
    }

    fn collect_entries(&mut self, directory: &mut ReadDir) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        loop {
            if self.started().elapsed() >= MAX_SCAN_TIME
                || self.entries_seen >= MAX_DIRECTORY_ENTRIES
            {
                self.limit_reached = true;
                break;
            }
            match directory.next() {
                Some(Ok(entry)) => {
                    self.entries_seen = self.entries_seen.saturating_add(1);
                    entries.push(entry);
                }
                Some(Err(_)) => self.incomplete = true,
                None => break,
            }
        }
        entries
    }

    fn note_extension(&mut self, browser: &str, name: &str, path: &Path) {
        if self.extensions_seen >= MAX_EXTENSION_ITEMS {
            self.limit_reached = true;
            return;
        }
        self.extensions_seen = self.extensions_seen.saturating_add(1);
        let name = safe_text(name, 160);
        let path = safe_text(&path.display().to_string(), 300);
        self.report
            .notes
            .push(format!("{browser} extension: {name} ({path})"));
    }

    fn finish(mut self) -> Report {
        let timed_out = self
            .started
            .is_some_and(|started| started.elapsed() >= MAX_SCAN_TIME);
        if self.limit_reached || timed_out {
            self.report.notes.push(
                "The browser extension inventory reached its scan limit; results may be incomplete."
                    .to_owned(),
            );
        }
        if self.incomplete {
            self.report.notes.push(
                "Some browser extension metadata could not be inspected safely; results may be incomplete."
                    .to_owned(),
            );
        }
        self.report.notes.truncate(MAX_EXTENSION_ITEMS + 2);
        let outcome = if self.incomplete || self.limit_reached || timed_out {
            CheckOutcome::Incomplete
        } else if self.extensions_seen > 0 {
            CheckOutcome::Finding
        } else {
            CheckOutcome::Clear
        };
        let summary = match outcome {
            CheckOutcome::Clear => {
                "Browser extension inventory completed with no extensions found."
            }
            CheckOutcome::Finding => "Browser extensions were found; review the installed items.",
            CheckOutcome::Incomplete => {
                "Browser extension inventory is incomplete; see scan notes and retained items."
            }
        };
        self.report.check_statuses.push(CheckStatus {
            section: "Browser Extensions",
            check: "Installed browser extensions",
            outcome,
            summary,
        });
        self.report
    }
}

fn scan_safari(root: &Path, scanner: &mut Scanner) {
    let was_incomplete = scanner.incomplete;
    let Some(entries) = scanner.directory_entries(root) else {
        if scanner.incomplete == was_incomplete {
            scanner
                .report
                .notes
                .push("No Safari extensions found.".to_owned());
        }
        return;
    };
    let mut found = false;
    for entry in entries {
        if scanner.stopped() {
            break;
        }
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
            Ok(_) => {
                scanner.incomplete = true;
                continue;
            }
            Err(_) => {
                scanner.incomplete = true;
                continue;
            }
        };
        if !metadata.is_file() && !metadata.is_dir() {
            continue;
        }
        found = true;
        let name = entry.file_name().to_string_lossy().into_owned();
        scanner.note_extension("Safari", &name, &path);
    }
    if !found && !scanner.stopped() && !scanner.incomplete {
        scanner
            .report
            .notes
            .push("No Safari extensions found.".to_owned());
    }
}

fn scan_chromium(root: &Path, browser: &str, scanner: &mut Scanner) {
    let Some(profiles) = scanner.directory_entries(root) else {
        return;
    };
    for profile in profiles {
        if scanner.stopped() {
            break;
        }
        let profile_path = profile.path();
        if !is_real_directory(&profile_path, scanner) {
            continue;
        }
        let extensions = profile_path.join("Extensions");
        let Some(extension_ids) = scanner.directory_entries(&extensions) else {
            continue;
        };
        for extension in extension_ids {
            if scanner.stopped() {
                break;
            }
            let extension_path = extension.path();
            if !is_real_directory(&extension_path, scanner) {
                continue;
            }
            let extension_id = extension.file_name().to_string_lossy().into_owned();
            let direct_manifest = extension_path.join("manifest.json");
            record_manifest(scanner, browser, &extension_id, &direct_manifest);

            let Some(versions) = scanner.directory_entries(&extension_path) else {
                continue;
            };
            for version in versions {
                if scanner.stopped() {
                    break;
                }
                let version_path = version.path();
                if !is_real_directory(&version_path, scanner) {
                    continue;
                }
                record_manifest(
                    scanner,
                    browser,
                    &extension_id,
                    &version_path.join("manifest.json"),
                );
            }
        }
    }
}

fn record_manifest(scanner: &mut Scanner, browser: &str, extension_id: &str, path: &Path) {
    if scanner.stopped() {
        return;
    }
    match read_manifest(path) {
        Ok(Some(name)) => scanner.note_extension(browser, &name, path),
        Ok(None) => scanner.note_extension(browser, extension_id, path),
        Err(()) => {
            if fs::symlink_metadata(path).is_ok() {
                scanner.incomplete = true;
                scanner.note_extension(browser, extension_id, path);
            }
        }
    }
}

fn read_manifest(path: &Path) -> Result<Option<String>, ()> {
    let before = fs::symlink_metadata(path).map_err(|_| ())?;
    if !before.is_file() || before.file_type().is_symlink() || before.len() > MAX_MANIFEST_BYTES {
        return Err(());
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| ())?;
    let opened = file.metadata().map_err(|_| ())?;
    if !same_file(&before, &opened) || opened.len() > MAX_MANIFEST_BYTES {
        return Err(());
    }
    let mut contents = Vec::with_capacity(opened.len().min(MAX_MANIFEST_BYTES) as usize);
    file.by_ref()
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|_| ())?;
    if contents.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(());
    }
    let after = fs::symlink_metadata(path).map_err(|_| ())?;
    if !same_file(&opened, &after) {
        return Err(());
    }
    let manifest: serde_json::Value = serde_json::from_slice(&contents).map_err(|_| ())?;
    Ok(manifest
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(|name| safe_text(name, 160)))
}

fn is_real_directory(path: &Path, scanner: &mut Scanner) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => true,
        Ok(metadata) if metadata.file_type().is_symlink() => {
            scanner.incomplete = true;
            false
        }
        Ok(_) => false,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => {
            scanner.incomplete = true;
            false
        }
    }
}

fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino() && left.is_dir() == right.is_dir()
}

fn safe_text(value: &str, maximum: usize) -> String {
    let mut output = value
        .chars()
        .filter(|character| !character.is_control())
        .take(maximum.min(MAX_NOTE_CHARS))
        .collect::<String>();
    if output.is_empty() {
        output.push_str("(unnamed)");
    }
    output
}
