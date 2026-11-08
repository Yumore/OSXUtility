use crate::error::AppError;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClamAvScanRequest {
    pub custom_path: Option<String>,
    pub skip_database_update: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClamAvThreat {
    pub path: String,
    pub virus: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ClamAvScanSummary {
    pub engine_version: Option<String>,
    pub known_viruses: u64,
    pub scanned_directories: u64,
    pub scanned_files: u64,
    pub infected_files: u64,
    pub threats: Vec<ClamAvThreat>,
}

impl ClamAvScanSummary {
    pub fn parse(output: &str) -> Self {
        let mut summary = Self::default();
        for line in output.lines() {
            let line = line.trim();
            if let Some((path, virus)) = line
                .strip_suffix(" FOUND")
                .and_then(|line| line.split_once(": "))
            {
                summary.threats.push(ClamAvThreat {
                    path: path.trim().to_owned(),
                    virus: virus.trim().to_owned(),
                });
                continue;
            }
            if let Some(value) = line.strip_prefix("Engine version: ") {
                summary.engine_version = Some(value.trim().to_owned());
            } else if let Some(value) = parse_counter(line, "Known viruses: ") {
                summary.known_viruses = value;
            } else if let Some(value) = parse_counter(line, "Scanned directories: ") {
                summary.scanned_directories = value;
            } else if let Some(value) = parse_counter(line, "Scanned files: ") {
                summary.scanned_files = value;
            } else if let Some(value) = parse_counter(line, "Infected files: ") {
                summary.infected_files = value;
            }
        }
        summary.threats.truncate(500);
        summary
    }
}

fn parse_counter(line: &str, prefix: &str) -> Option<u64> {
    line.strip_prefix(prefix)?.trim().parse().ok()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClamAvStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl ClamAvStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClamAvUpdateResult {
    pub status: ClamAvStatus,
    pub database_path: String,
    pub updater_path: String,
    pub exit_code: Option<i32>,
    pub rate_limited: bool,
    pub output: String,
    pub elapsed_milliseconds: u128,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClamAvRuntimeUpdateResult {
    pub status: ClamAvStatus,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub runtime_path: String,
    pub release_url: Option<String>,
    pub elapsed_milliseconds: u128,
    pub output: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClamAvScanResult {
    pub status: ClamAvStatus,
    pub scan_level: String,
    pub target_path: String,
    pub scanner_path: String,
    pub database_path: String,
    pub update: Option<ClamAvUpdateResult>,
    pub scan_exit_code: Option<i32>,
    pub elapsed_milliseconds: u128,
    pub summary: ClamAvScanSummary,
    pub output: String,
    pub message: String,
}

pub trait ClamAvScanner: Send + Sync {
    fn scan(&self, request: &ClamAvScanRequest) -> Result<ClamAvScanResult, AppError>;

    fn update_database(&self) -> Result<ClamAvUpdateResult, AppError>;

    fn update_runtime(&self) -> Result<ClamAvRuntimeUpdateResult, AppError>;

    fn ensure_local_scan_ready(&self) -> Result<(), AppError>;

    fn cancel_scan(&self) -> Result<(), AppError>;
}

pub fn validate_custom_path(path: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
        return Ok(None);
    };
    let expanded = crate::path_expansion::expand_windows_environment_variables(path);
    let canonical = Path::new(&expanded)
        .canonicalize()
        .map_err(|error| AppError::new(format!("解析 ClamAV 扫描路径失败：{error}")))?;
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

pub fn scan_status(
    exit_code: Option<i32>,
    scanned_files: u64,
    infected_files: u64,
    timed_out: bool,
) -> ClamAvStatus {
    if timed_out {
        if scanned_files > 0 {
            ClamAvStatus::Partial
        } else {
            ClamAvStatus::Failure
        }
    } else {
        match exit_code {
            Some(0) => ClamAvStatus::Success,
            Some(1) => ClamAvStatus::Partial,
            Some(_) if scanned_files == 0 && infected_files == 0 => ClamAvStatus::Failure,
            Some(_) => ClamAvStatus::Partial,
            None if scanned_files == 0 && infected_files == 0 => ClamAvStatus::Failure,
            None => ClamAvStatus::Partial,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{scan_status, ClamAvScanSummary, ClamAvStatus};

    #[test]
    fn parses_clamav_threat_and_summary_lines() {
        let summary = ClamAvScanSummary::parse(
            "C:\\Users\\sample.exe: Win.Test FOUND\nEngine version: 1.2.3\nKnown viruses: 420\nScanned directories: 12\nScanned files: 99\nInfected files: 1\n",
        );
        assert_eq!(summary.engine_version.as_deref(), Some("1.2.3"));
        assert_eq!(summary.known_viruses, 420);
        assert_eq!(summary.scanned_directories, 12);
        assert_eq!(summary.scanned_files, 99);
        assert_eq!(summary.infected_files, 1);
        assert_eq!(summary.threats.len(), 1);
        assert_eq!(summary.threats[0].virus, "Win.Test");
    }

    #[test]
    fn distinguishes_clean_infected_failed_and_timed_out_scans() {
        assert_eq!(scan_status(Some(0), 3, 0, false), ClamAvStatus::Success);
        assert_eq!(scan_status(Some(1), 3, 1, false), ClamAvStatus::Partial);
        assert_eq!(scan_status(Some(2), 0, 0, false), ClamAvStatus::Failure);
        assert_eq!(scan_status(Some(2), 3, 0, false), ClamAvStatus::Partial);
        assert_eq!(scan_status(Some(2), 0, 1, false), ClamAvStatus::Partial);
        assert_eq!(scan_status(None, 0, 0, true), ClamAvStatus::Failure);
        assert_eq!(scan_status(None, 3, 0, true), ClamAvStatus::Partial);
    }
}
