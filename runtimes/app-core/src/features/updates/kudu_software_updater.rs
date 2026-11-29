use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::collections::BTreeSet;

pub const WINDOWS_SOFTWARE_MANAGERS: [SoftwarePackageManager; 4] = [
    SoftwarePackageManager::WinGet,
    SoftwarePackageManager::Chocolatey,
    SoftwarePackageManager::Scoop,
    SoftwarePackageManager::Npm,
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SoftwarePackageManager {
    WinGet,
    Chocolatey,
    Scoop,
    Npm,
    Homebrew,
    Apt,
    Dnf,
    Pacman,
}

impl SoftwarePackageManager {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WinGet => "winget",
            Self::Chocolatey => "choco",
            Self::Scoop => "scoop",
            Self::Npm => "npm",
            Self::Homebrew => "brew",
            Self::Apt => "apt",
            Self::Dnf => "dnf",
            Self::Pacman => "pacman",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WinGet => "winget",
            Self::Chocolatey => "Chocolatey",
            Self::Scoop => "Scoop",
            Self::Npm => "npm",
            Self::Homebrew => "Homebrew",
            Self::Apt => "APT",
            Self::Dnf => "DNF",
            Self::Pacman => "Pacman",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "winget" | "msstore" => Some(Self::WinGet),
            "choco" => Some(Self::Chocolatey),
            "scoop" => Some(Self::Scoop),
            "npm" => Some(Self::Npm),
            "brew" => Some(Self::Homebrew),
            "apt" => Some(Self::Apt),
            "dnf" => Some(Self::Dnf),
            "pacman" => Some(Self::Pacman),
            _ => None,
        }
    }

    pub fn is_windows_manager(self) -> bool {
        WINDOWS_SOFTWARE_MANAGERS.contains(&self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareUpdateSeverity {
    Major,
    Minor,
    Patch,
    Unknown,
}

impl SoftwareUpdateSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::Patch => "Patch",
            Self::Unknown => "Update",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Major => 0,
            Self::Minor => 1,
            Self::Patch => 2,
            Self::Unknown => 3,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdatableSoftware {
    pub id: String,
    pub name: String,
    pub current_version: String,
    pub available_version: String,
    pub source: String,
    pub severity: SoftwareUpdateSeverity,
    pub selected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpToDateSoftware {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwarePackageManagerStatus {
    pub name: SoftwarePackageManager,
    pub available: bool,
    pub outdated_count: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateCheckResult {
    pub apps: Vec<UpdatableSoftware>,
    pub up_to_date: Vec<UpToDateSoftware>,
    pub total_count: usize,
    pub major_count: usize,
    pub minor_count: usize,
    pub patch_count: usize,
    pub package_manager_available: bool,
    pub package_manager_name: Option<SoftwarePackageManager>,
    pub managers: Vec<SoftwarePackageManagerStatus>,
}

impl SoftwareUpdateCheckResult {
    pub fn from_managers(
        results: impl IntoIterator<
            Item = (
                SoftwarePackageManager,
                bool,
                Vec<UpdatableSoftware>,
                Vec<UpToDateSoftware>,
                Option<String>,
            ),
        >,
    ) -> Self {
        let mut apps = Vec::new();
        let mut up_to_date = Vec::new();
        let mut managers = Vec::new();
        for (name, available, manager_apps, manager_up_to_date, error) in results {
            managers.push(SoftwarePackageManagerStatus {
                name,
                available,
                outdated_count: manager_apps.len(),
                error,
            });
            apps.extend(manager_apps);
            up_to_date.extend(manager_up_to_date);
        }
        let major_count = apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Major)
            .count();
        let minor_count = apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Minor)
            .count();
        let patch_count = apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Patch)
            .count();
        let package_manager_name = managers
            .iter()
            .find(|manager| manager.available)
            .map(|manager| manager.name);
        let package_manager_available = package_manager_name.is_some();
        Self {
            total_count: apps.len(),
            apps,
            up_to_date,
            major_count,
            minor_count,
            patch_count,
            package_manager_available,
            package_manager_name,
            managers,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateRequestItem {
    pub id: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateProgress {
    pub phase: SoftwareUpdateProgressPhase,
    pub current: usize,
    pub total: usize,
    pub current_app: String,
    pub percent: u8,
    pub status: SoftwareUpdateProgressStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareUpdateProgressPhase {
    Checking,
    Updating,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareUpdateProgressStatus {
    InProgress,
    Done,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateFailure {
    pub app_id: String,
    pub name: String,
    pub reason: String,
    pub source: Option<String>,
    pub suggested_commands: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SoftwareUpdateRunResult {
    pub succeeded: usize,
    pub failed: usize,
    pub errors: Vec<SoftwareUpdateFailure>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateBatchReceipt {
    pub apps: Vec<UpdatableSoftware>,
    pub result: SoftwareUpdateRunResult,
    pub elapsed_milliseconds: u128,
}

pub trait KuduSoftwareUpdaterProvider: Send + Sync {
    fn check_for_updates(
        &self,
        managers: &[SoftwarePackageManager],
        cancellation: &CancellationToken,
    ) -> Result<SoftwareUpdateCheckResult, AppError>;

    fn update_selected(
        &self,
        items: &[SoftwareUpdateRequestItem],
        cancellation: &CancellationToken,
        on_progress: &mut dyn FnMut(SoftwareUpdateProgress),
    ) -> Result<SoftwareUpdateRunResult, AppError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdaterPreferences {
    pub enabled_managers: Vec<SoftwarePackageManager>,
    pub ignored_ids: Vec<String>,
}

impl Default for SoftwareUpdaterPreferences {
    fn default() -> Self {
        Self {
            enabled_managers: WINDOWS_SOFTWARE_MANAGERS.to_vec(),
            ignored_ids: Vec::new(),
        }
    }
}

impl SoftwareUpdaterPreferences {
    pub fn normalized_windows_managers(&self) -> Vec<SoftwarePackageManager> {
        let configured: BTreeSet<_> = self
            .enabled_managers
            .iter()
            .copied()
            .filter(|manager| manager.is_windows_manager())
            .collect();
        if configured.is_empty() {
            return WINDOWS_SOFTWARE_MANAGERS.to_vec();
        }
        WINDOWS_SOFTWARE_MANAGERS
            .into_iter()
            .filter(|manager| configured.contains(manager))
            .collect()
    }

    pub fn is_ignored(&self, app: &UpdatableSoftware) -> bool {
        let key = software_app_key(&app.source, &app.id);
        self.ignored_ids
            .iter()
            .any(|ignored| ignored == &key || ignored == &app.id)
    }

    pub fn ignore(&mut self, source: &str, id: &str) {
        let key = software_app_key(source, id);
        if !self.ignored_ids.contains(&key) {
            self.ignored_ids.push(key);
        }
    }

    pub fn unignore(&mut self, source: &str, id: &str) {
        let key = software_app_key(source, id);
        self.ignored_ids
            .retain(|ignored| ignored != &key && ignored != id);
    }
}

pub fn software_app_key(source: &str, id: &str) -> String {
    format!("{source}\u{241f}{id}")
}

pub fn package_manager_for_source(source: &str) -> SoftwarePackageManager {
    SoftwarePackageManager::parse(source).unwrap_or(SoftwarePackageManager::WinGet)
}

pub fn validate_software_update_id(id: &str, source: &str) -> bool {
    if id.is_empty() || id.len() > 200 || id.chars().any(char::is_whitespace) {
        return false;
    }
    let bytes = id.as_bytes();
    match package_manager_for_source(source) {
        SoftwarePackageManager::WinGet => {
            (bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_')
                && bytes.iter().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+')
                })
        }
        SoftwarePackageManager::Chocolatey => {
            bytes[0].is_ascii_alphanumeric()
                && bytes
                    .iter()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        }
        SoftwarePackageManager::Scoop => {
            bytes[0].is_ascii_alphanumeric()
                && bytes.iter().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+')
                })
        }
        SoftwarePackageManager::Npm => validate_npm_id(id),
        SoftwarePackageManager::Homebrew => {
            (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
                && bytes.iter().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'@' | b'.' | b'_' | b'+' | b'-' | b'/')
                })
        }
        SoftwarePackageManager::Apt
        | SoftwarePackageManager::Dnf
        | SoftwarePackageManager::Pacman => {
            bytes[0].is_ascii_alphanumeric()
                && bytes.iter().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-' | b':')
                })
        }
    }
}

fn validate_npm_id(id: &str) -> bool {
    let package = id.strip_prefix('@').map_or(id, |value| {
        value.split_once('/').map_or("", |(_, package)| package)
    });
    let Some(first) = package.as_bytes().first() else {
        return false;
    };
    let scope_is_valid = !id.starts_with('@')
        || id.split_once('/').is_some_and(|(scope, _)| {
            scope.len() > 1
                && scope.as_bytes()[1].is_ascii_alphanumeric()
                && scope[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        });
    first.is_ascii_alphanumeric()
        && package
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && scope_is_valid
}

pub fn compute_update_severity(current: &str, available: &str) -> SoftwareUpdateSeverity {
    let Some(current) = parse_semver_prefix(current) else {
        return SoftwareUpdateSeverity::Unknown;
    };
    let Some(available) = parse_semver_prefix(available) else {
        return SoftwareUpdateSeverity::Unknown;
    };
    if available.0 > current.0 {
        SoftwareUpdateSeverity::Major
    } else if available.0 == current.0 && available.1 > current.1 {
        SoftwareUpdateSeverity::Minor
    } else if available.0 == current.0 && available.1 == current.1 && available.2 > current.2 {
        SoftwareUpdateSeverity::Patch
    } else {
        SoftwareUpdateSeverity::Unknown
    }
}

fn parse_semver_prefix(value: &str) -> Option<(u64, u64, u64)> {
    let value = value.trim_start_matches(['<', '>', ' ', 'v', 'V']);
    let mut parts = value.split('.');
    let parse = |part: Option<&str>| -> Option<u64> {
        let part = part?;
        let digits: String = part.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        (!digits.is_empty()).then(|| digits.parse().ok()).flatten()
    };
    Some((
        parse(parts.next())?,
        parse(parts.next())?,
        parse(parts.next()).unwrap_or(0),
    ))
}

pub fn clean_package_manager_output(value: &str) -> String {
    let without_ansi = strip_ansi_sequences(value);
    without_ansi
        .split('\n')
        .map(|line| {
            line.split('\r')
                .rev()
                .find(|part| !part.trim().is_empty())
                .unwrap_or("")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_ansi_sequences(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            output.push(ch);
        }
    }
    output
}

pub fn parse_chocolatey_outdated_output(stdout: &str) -> Vec<UpdatableSoftware> {
    clean_package_manager_output(stdout)
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('|');
            let id = columns.next()?.trim();
            let current = columns.next()?.trim();
            let available = columns.next()?.trim();
            let pinned = columns.next().unwrap_or_default().trim();
            if id.is_empty()
                || current.is_empty()
                || available.is_empty()
                || pinned.eq_ignore_ascii_case("true")
                || current == available
            {
                return None;
            }
            Some(UpdatableSoftware {
                id: id.to_owned(),
                name: id.to_owned(),
                current_version: current.to_owned(),
                available_version: available.to_owned(),
                source: SoftwarePackageManager::Chocolatey.as_str().to_owned(),
                severity: compute_update_severity(current, available),
                selected: true,
            })
        })
        .collect()
}

pub fn parse_chocolatey_list_output(stdout: &str) -> Vec<UpToDateSoftware> {
    clean_package_manager_output(stdout)
        .lines()
        .filter_map(|line| {
            let (id, version) = line.split_once('|')?;
            let id = id.trim();
            let version = version.trim();
            (!id.is_empty() && !version.is_empty()).then(|| UpToDateSoftware {
                id: id.to_owned(),
                name: id.to_owned(),
                version: version.to_owned(),
                source: SoftwarePackageManager::Chocolatey.as_str().to_owned(),
            })
        })
        .collect()
}

pub fn parse_npm_outdated_output(stdout: &str) -> Vec<UpdatableSoftware> {
    let Ok(packages) = serde_json::from_str::<serde_json::Value>(stdout) else {
        return Vec::new();
    };
    let Some(packages) = packages.as_object() else {
        return Vec::new();
    };
    packages
        .iter()
        .filter_map(|(id, versions)| {
            let current = versions
                .get("current")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let available = versions
                .get("latest")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .or_else(|| versions.get("wanted").and_then(serde_json::Value::as_str))?;
            if available.is_empty() || (!current.is_empty() && current == available) {
                return None;
            }
            Some(UpdatableSoftware {
                id: id.clone(),
                name: id.clone(),
                current_version: if current.is_empty() { "—" } else { current }.to_owned(),
                available_version: available.to_owned(),
                source: SoftwarePackageManager::Npm.as_str().to_owned(),
                severity: compute_update_severity(current, available),
                selected: true,
            })
        })
        .collect()
}

pub fn parse_npm_installed_output(stdout: &str) -> Vec<UpToDateSoftware> {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(stdout) else {
        return Vec::new();
    };
    data.get("dependencies")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|dependencies| dependencies.iter())
        .map(|(id, info)| UpToDateSoftware {
            id: id.clone(),
            name: id.clone(),
            version: info
                .get("version")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            source: SoftwarePackageManager::Npm.as_str().to_owned(),
        })
        .collect()
}

pub fn parse_scoop_status_output(stdout: &str) -> Vec<UpdatableSoftware> {
    let lines = clean_package_manager_output(stdout)
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let Some(header_index) = lines
        .iter()
        .position(|line| line.contains("Installed Version") && line.contains("Latest Version"))
    else {
        return Vec::new();
    };
    let header = &lines[header_index];
    let installed_start = header.find("Installed Version").unwrap_or(0);
    let latest_start = header.find("Latest Version").unwrap_or(header.len());
    if installed_start >= latest_start {
        return Vec::new();
    }
    lines
        .iter()
        .skip(header_index + 1)
        .filter(|line| !line.trim().is_empty() && !is_dash_separator(line))
        .filter_map(|line| {
            let name = line.get(..installed_start)?.trim();
            let current = line.get(installed_start..latest_start)?.trim();
            let available = line
                .get(latest_start..)?
                .split_whitespace()
                .next()
                .unwrap_or_default();
            if name.is_empty() || available.is_empty() || current == available {
                return None;
            }
            Some(UpdatableSoftware {
                id: name.to_owned(),
                name: name.to_owned(),
                current_version: current.to_owned(),
                available_version: available.to_owned(),
                source: SoftwarePackageManager::Scoop.as_str().to_owned(),
                severity: compute_update_severity(current, available),
                selected: true,
            })
        })
        .collect()
}

pub fn parse_scoop_export_output(stdout: &str) -> Vec<UpToDateSoftware> {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(stdout) else {
        return Vec::new();
    };
    let entries = data
        .as_array()
        .or_else(|| data.get("apps").and_then(serde_json::Value::as_array));
    entries
        .into_iter()
        .flat_map(|entries| entries.iter())
        .filter_map(|entry| {
            let id = entry.get("Name").or_else(|| entry.get("name"))?.as_str()?;
            let version = entry
                .get("Version")
                .or_else(|| entry.get("version"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            Some(UpToDateSoftware {
                id: id.to_owned(),
                name: id.to_owned(),
                version: version.to_owned(),
                source: SoftwarePackageManager::Scoop.as_str().to_owned(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WingetColumn {
    pub label: String,
    pub start: usize,
}

const WINGET_COLUMN_NAMES: [&str; 5] = ["name", "id", "version", "available", "source"];

pub fn parse_winget_upgrade_output(stdout: &str) -> Vec<UpdatableSoftware> {
    let Some((columns, rows)) = locate_winget_table(stdout, 5) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|line| {
            let values = winget_cells(line, &columns, 5);
            let [name, id, current, available, source] = values.as_slice() else {
                return None;
            };
            let current = strip_winget_version_marker(current);
            let available = strip_winget_version_marker(available);
            if id.is_empty()
                || id.chars().any(char::is_whitespace)
                || current.is_empty()
                || available.is_empty()
                || current == available
            {
                return None;
            }
            let severity = compute_update_severity(&current, &available);
            Some(UpdatableSoftware {
                id: id.to_owned(),
                name: strip_trailing_version(name),
                current_version: current,
                available_version: available.clone(),
                source: if source.is_empty() {
                    "winget".to_owned()
                } else {
                    source.clone()
                },
                severity,
                selected: true,
            })
        })
        .collect()
}

pub fn parse_winget_list_output(stdout: &str) -> Vec<UpToDateSoftware> {
    let Some((columns, rows)) = locate_winget_table(stdout, 3) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|line| {
            let values = winget_cells(line, &columns, 5);
            let [name, id, version, _, source] = values.as_slice() else {
                return None;
            };
            let version = strip_winget_version_marker(version);
            if id.is_empty()
                || version.is_empty()
                || version == "Unknown"
                || id.starts_with("ARP\\")
            {
                return None;
            }
            Some(UpToDateSoftware {
                id: id.to_owned(),
                name: strip_trailing_version(name),
                version,
                source: if source.is_empty() {
                    "winget".to_owned()
                } else {
                    source.clone()
                },
            })
        })
        .collect()
}

fn locate_winget_table(
    stdout: &str,
    min_columns: usize,
) -> Option<(Vec<WingetColumn>, Vec<String>)> {
    let lines = clean_package_manager_output(stdout)
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let separator = (1..lines.len())
        .find(|index| !lines[*index - 1].trim().is_empty() && is_dash_separator(&lines[*index]))?;
    let header = &lines[separator - 1];
    let tokens = header
        .split_whitespace()
        .scan(0_usize, |offset, label| {
            let found = header[*offset..].find(label)? + *offset;
            let start = display_width(&header[..found]);
            *offset = found + label.len();
            Some(WingetColumn {
                label: label.to_owned(),
                start,
            })
        })
        .collect::<Vec<_>>();
    let columns = merge_winget_header_words(tokens, &lines[separator + 1..]);
    if columns.len() < min_columns {
        return None;
    }
    let id_start = columns.get(1)?.start;
    let id_end = columns.get(2)?.start;
    let mut rows = Vec::new();
    for line in lines
        .iter()
        .skip(separator + 1)
        .filter(|line| !line.trim().is_empty())
    {
        if line
            .trim_start()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit())
        {
            let id = slice_display_columns(line, id_start, id_end)
                .trim()
                .to_owned();
            if id.is_empty()
                || id.chars().any(char::is_whitespace)
                || line.trim_end().ends_with('.')
            {
                break;
            }
        }
        rows.push(line.clone());
    }
    Some((columns, rows))
}

fn merge_winget_header_words(tokens: Vec<WingetColumn>, body: &[String]) -> Vec<WingetColumn> {
    if tokens.iter().all(|column| {
        WINGET_COLUMN_NAMES
            .iter()
            .any(|name| column.label.eq_ignore_ascii_case(name))
    }) {
        return tokens;
    }

    let rows: Vec<_> = body
        .iter()
        .filter(|line| !line.trim().is_empty())
        .take_while(|line| {
            // WinGet summaries start with a count followed by a space.
            line.contains("  ")
                || !line
                    .trim_start()
                    .split_once(char::is_whitespace)
                    .is_some_and(|(first, _)| first.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .collect();
    if rows.is_empty() {
        return tokens;
    }
    let data_width = rows
        .iter()
        .map(|row| display_width(row.trim_end()))
        .max()
        .unwrap_or(0);

    let mut columns: Vec<WingetColumn> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if let Some(previous) = columns.last_mut() {
            if token.start < data_width
                && token.start == previous.start + display_width(&previous.label) + 1
            {
                // A single space can be part of a heading, such as Korean "장치 ID".
                // A real column has a value starting at this offset in the rows.
                let (mut starts, mut cuts) = (0, 0);
                for line in &rows {
                    let before = slice_display_columns(line, token.start - 1, token.start);
                    let at = slice_display_columns(line, token.start, token.start + 1);
                    if !before.trim().is_empty() {
                        cuts += 1;
                    } else if !at.trim().is_empty() {
                        starts += 1;
                    }
                }
                if starts <= cuts {
                    previous.label.push(' ');
                    previous.label.push_str(&token.label);
                    continue;
                }
            }
        }
        columns.push(token);
    }
    columns
}

fn is_dash_separator(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3
        && trimmed
            .split_whitespace()
            .all(|column| column.chars().all(|ch| ch == '-'))
}

fn winget_cells(line: &str, columns: &[WingetColumn], max_columns: usize) -> Vec<String> {
    let english = columns.iter().all(|column| {
        WINGET_COLUMN_NAMES
            .iter()
            .any(|name| column.label.eq_ignore_ascii_case(name))
    });
    let mut cells = vec![String::new(); max_columns];
    for (index, column) in columns.iter().take(max_columns).enumerate() {
        let logical = if english {
            WINGET_COLUMN_NAMES
                .iter()
                .position(|name| column.label.eq_ignore_ascii_case(name))
        } else {
            Some(index)
        };
        if let Some(logical) = logical {
            let end = columns
                .get(index + 1)
                .map(|next| next.start)
                .unwrap_or(usize::MAX);
            cells[logical] = slice_display_columns(line, column.start, end)
                .trim()
                .to_owned();
        }
    }
    cells
}

fn display_width(value: &str) -> usize {
    value.chars().map(character_display_width).sum()
}

fn slice_display_columns(value: &str, start: usize, end: usize) -> String {
    let mut output = String::new();
    let mut column = 0;
    for ch in value.chars() {
        if column >= end {
            break;
        }
        if column >= start {
            output.push(ch);
        }
        column += character_display_width(ch);
    }
    output
}

fn character_display_width(ch: char) -> usize {
    let code = ch as u32;
    if (0x0300..=0x036f).contains(&code) {
        0
    } else if matches!(
        code,
        0x1100..=0x115f
            | 0x2e80..=0x303e
            | 0x3041..=0x33ff
            | 0x3400..=0x4dbf
            | 0x4e00..=0x9fff
            | 0xa000..=0xa4cf
            | 0xa960..=0xa97f
            | 0xac00..=0xd7a3
            | 0xf900..=0xfaff
            | 0xfe10..=0xfe19
            | 0xfe30..=0xfe6f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f300..=0x1f64f
            | 0x1f900..=0x1f9ff
            | 0x20000..=0x3fffd
    ) {
        2
    } else {
        1
    }
}

fn strip_winget_version_marker(value: &str) -> String {
    value
        .strip_prefix("> ")
        .or_else(|| value.strip_prefix("< "))
        .unwrap_or(value)
        .to_owned()
}

fn strip_trailing_version(value: &str) -> String {
    let trimmed = value.trim();
    let Some((name, suffix)) = trimmed.rsplit_once(' ') else {
        return trimmed.to_owned();
    };
    let version = suffix.strip_prefix('v').unwrap_or(suffix);
    if !version.is_empty() && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
        name.trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn partition_ignored_apps(
    apps: Vec<UpdatableSoftware>,
    preferences: &SoftwareUpdaterPreferences,
) -> (Vec<UpdatableSoftware>, Vec<UpdatableSoftware>) {
    let mut visible = Vec::new();
    let mut ignored = Vec::new();
    for app in apps {
        if preferences.is_ignored(&app) {
            ignored.push(app);
        } else {
            visible.push(app);
        }
    }
    (visible, ignored)
}

#[cfg(test)]
mod tests {
    use super::{
        clean_package_manager_output, compute_update_severity, package_manager_for_source,
        parse_chocolatey_list_output, parse_chocolatey_outdated_output, parse_npm_installed_output,
        parse_npm_outdated_output, parse_scoop_export_output, parse_scoop_status_output,
        parse_winget_list_output, parse_winget_upgrade_output, partition_ignored_apps,
        validate_software_update_id, SoftwarePackageManager, SoftwareUpdateCheckResult,
        SoftwareUpdateSeverity, SoftwareUpdaterPreferences, UpToDateSoftware, UpdatableSoftware,
    };

    #[test]
    fn manager_defaults_and_source_routes_match_windows_aggregation_contract() {
        assert_eq!(
            package_manager_for_source("msstore"),
            SoftwarePackageManager::WinGet
        );
        assert_eq!(
            SoftwareUpdaterPreferences::default().normalized_windows_managers(),
            super::WINDOWS_SOFTWARE_MANAGERS.to_vec()
        );
        assert_eq!(
            SoftwareUpdaterPreferences {
                enabled_managers: vec![],
                ignored_ids: vec![]
            }
            .normalized_windows_managers(),
            super::WINDOWS_SOFTWARE_MANAGERS.to_vec()
        );
    }

    #[test]
    fn validates_ids_per_manager_without_allowing_argument_injection() {
        assert!(validate_software_update_id(
            "Microsoft.WindowsTerminal",
            "winget"
        ));
        assert!(validate_software_update_id("@scope/package", "npm"));
        assert!(validate_software_update_id("7zip+nightly", "scoop"));
        assert!(!validate_software_update_id("--source", "winget"));
        assert!(!validate_software_update_id("--force", "choco"));
        assert!(!validate_software_update_id("--help", "scoop"));
        assert!(!validate_software_update_id("pkg name", "npm"));
        assert!(!validate_software_update_id("@scope/../pkg", "npm"));
    }

    #[test]
    fn computes_semver_severity_and_unknown_versions() {
        assert_eq!(
            compute_update_severity("1.2.3", "2.0.0"),
            SoftwareUpdateSeverity::Major
        );
        assert_eq!(
            compute_update_severity("1.2", "1.3"),
            SoftwareUpdateSeverity::Minor
        );
        assert_eq!(
            compute_update_severity("1.2.3", "1.2.4"),
            SoftwareUpdateSeverity::Patch
        );
        assert_eq!(
            compute_update_severity("—", "latest"),
            SoftwareUpdateSeverity::Unknown
        );
        assert_eq!(
            compute_update_severity("1.2.3", "1.2.3"),
            SoftwareUpdateSeverity::Unknown
        );
    }

    #[test]
    fn strips_terminal_control_and_carriage_return_overwrites() {
        assert_eq!(
            clean_package_manager_output("\u{1b}[31mold\u{1b}[0m\rnew\n"),
            "new\n"
        );
    }

    #[test]
    fn parses_chocolatey_outdated_rows_and_skips_pinned_or_equal_versions() {
        let apps =
            parse_chocolatey_outdated_output("a|1.0|1.1|false\nb|2.0|2.1|true\nc|3.0|3.0|false\n");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "a");
        assert_eq!(parse_chocolatey_list_output("a|1.0\n")[0].version, "1.0");
    }

    #[test]
    fn parses_scoop_tables_and_both_export_shapes() {
        let apps = parse_scoop_status_output(
            "Name                 Installed Version Latest Version\n----                 ----------------- --------------\nfoo                  1.0               1.1\n",
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "foo");
        assert_eq!(
            parse_scoop_export_output(r#"{"apps":[{"Name":"foo","Version":"1.0"}]}"#)[0].id,
            "foo"
        );
        assert_eq!(
            parse_scoop_export_output(r#"[{"name":"foo","version":"1.0"}]"#)[0].id,
            "foo"
        );
    }

    #[test]
    fn parses_npm_outdated_json_even_when_current_version_is_missing() {
        let apps = parse_npm_outdated_output(r#"{"pkg":{"wanted":"1.1.0","latest":"2.0.0"}}"#);
        assert_eq!(apps[0].current_version, "—");
        assert_eq!(apps[0].severity, SoftwareUpdateSeverity::Unknown);
        assert_eq!(
            parse_npm_installed_output(r#"{"dependencies":{"pkg":{"version":"1.0"}}}"#)[0].id,
            "pkg"
        );
    }

    #[test]
    fn parses_winget_english_and_cjk_width_output_without_splitting_columns() {
        let english = "Name                 Id                       Version Available Source\n-------------------- ------------------------ ------- --------- ------\nTool                 Vendor.Tool              1.0.0   1.1.0     winget\n";
        let parsed = parse_winget_upgrade_output(english);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "Vendor.Tool");
        let cjk = "名称                 ID                       版本    可用版本  来源\n-------------------- ------------------------ ------- --------- ------\n工具                 Vendor.Tool              1.0.0   1.1.0     winget\n";
        assert_eq!(parse_winget_upgrade_output(cjk).len(), 1);
        assert_eq!(parse_winget_list_output(english)[0].version, "1.0.0");
    }

    #[test]
    fn preserves_full_winget_id_with_multi_word_korean_headers() {
        let output = concat!(
            "이름 장치 ID         버전 사용 가능 원본\r\n",
            "-----------------------------------------\r\n",
            "App  Contoso.Sample  1.0  2.0       winget\r\n",
            "1 업그레이드를 사용할 수 있습니다.\r\n",
        );
        let updates = parse_winget_upgrade_output(output);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id, "Contoso.Sample");
        assert_eq!(updates[0].current_version, "1.0");
        assert_eq!(updates[0].available_version, "2.0");
        assert_eq!(updates[0].source, "winget");
        assert_eq!(parse_winget_list_output(output)[0].id, "Contoso.Sample");

        let without_source = output.replace("winget\r\n", "\r\n");
        let updates = parse_winget_upgrade_output(&without_source);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id, "Contoso.Sample");
        assert_eq!(updates[0].source, "winget");
    }

    #[test]
    fn ignores_use_composite_keys_but_keep_legacy_bare_id_compatibility() {
        let app = UpdatableSoftware {
            id: "same".to_owned(),
            name: "same".to_owned(),
            current_version: "1".to_owned(),
            available_version: "2".to_owned(),
            source: "scoop".to_owned(),
            severity: SoftwareUpdateSeverity::Major,
            selected: true,
        };
        let mut preferences = SoftwareUpdaterPreferences::default();
        preferences.ignore("scoop", "same");
        assert!(preferences.is_ignored(&app));
        preferences.unignore("scoop", "same");
        preferences.ignored_ids.push("same".to_owned());
        let (visible, ignored) = partition_ignored_apps(vec![app], &preferences);
        assert!(visible.is_empty());
        assert_eq!(ignored.len(), 1);
    }

    #[test]
    fn aggregates_manager_statuses_and_update_severity_counts() {
        let app = UpdatableSoftware {
            id: "a".to_owned(),
            name: "a".to_owned(),
            current_version: "1.0.0".to_owned(),
            available_version: "2.0.0".to_owned(),
            source: "winget".to_owned(),
            severity: SoftwareUpdateSeverity::Major,
            selected: true,
        };
        let result = SoftwareUpdateCheckResult::from_managers([(
            SoftwarePackageManager::WinGet,
            true,
            vec![app],
            vec![UpToDateSoftware {
                id: "b".to_owned(),
                name: "b".to_owned(),
                version: "1".to_owned(),
                source: "winget".to_owned(),
            }],
            None,
        )]);
        assert_eq!(result.total_count, 1);
        assert_eq!(result.major_count, 1);
        assert!(result.package_manager_available);
        assert_eq!(result.managers[0].outdated_count, 1);
    }
}
