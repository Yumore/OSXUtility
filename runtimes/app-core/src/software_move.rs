use crate::error::AppError;
use crate::installed_applications::InstalledApplication;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareDirectoryEntry {
    pub name: String,
    pub path: String,
    pub parent: String,
    pub byte_count: u64,
    pub is_link: bool,
    pub suggestion: String,
    pub recommended_destination: Option<String>,
    pub registered_applications: Vec<String>,
    pub registered_locations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftwareMoveAudit {
    pub scanned_roots: Vec<String>,
    pub entries: Vec<SoftwareDirectoryEntry>,
    pub scan_errors: Vec<String>,
    pub total_megabytes: f64,
}

pub trait SoftwareDirectoryScanner: Send + Sync {
    fn scan(
        &self,
        system_drive_root: &str,
        target_drive: &str,
        applications: &[InstalledApplication],
        minimum_megabytes: u64,
    ) -> Result<SoftwareMoveAudit, AppError>;
}

pub fn total_megabytes(entries: &[SoftwareDirectoryEntry]) -> f64 {
    let bytes = entries
        .iter()
        .fold(0u64, |total, entry| total.saturating_add(entry.byte_count));
    (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::{total_megabytes, SoftwareDirectoryEntry};

    #[test]
    fn totals_software_directory_megabytes_to_one_decimal() {
        let entries = [SoftwareDirectoryEntry {
            name: "Example".to_owned(),
            path: "C:\\Example".to_owned(),
            parent: "C:\\".to_owned(),
            byte_count: 1_625_702,
            is_link: false,
            suggestion: String::new(),
            recommended_destination: None,
            registered_applications: Vec::new(),
            registered_locations: Vec::new(),
        }];
        assert_eq!(total_megabytes(&entries), 1.6);
    }
}
