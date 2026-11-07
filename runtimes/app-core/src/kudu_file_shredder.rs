use crate::cancellation::CancellationToken;
use std::path::PathBuf;

pub const KUDU_FILE_SHREDDER_CONFIRMATION: &str = "SHRED-SELECTED-KUDU-FILES";
pub const KUDU_FILE_SHREDDER_MAX_SELECTIONS: usize = 100;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduShredEntry {
    pub id: String,
    pub path: String,
    pub name: String,
    pub is_directory: bool,
    pub size_bytes: u64,
    pub file_count: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduShredScanResult {
    pub scan_id: String,
    pub entries: Vec<KuduShredEntry>,
    pub skipped: usize,
    pub depth_limited: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduShredProgress {
    pub current_path: String,
    pub files_completed: usize,
    pub total_files: usize,
    pub bytes_completed: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduShredError {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduShredResult {
    pub shredded_files: usize,
    pub failed_files: usize,
    pub bytes_overwritten: u64,
    pub cancelled: bool,
    pub depth_limited: bool,
    pub errors: Vec<KuduShredError>,
}

pub trait KuduFileShredderProvider: Send + Sync {
    fn scan_paths(
        &self,
        paths: &[PathBuf],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduShredProgress),
    ) -> Result<KuduShredScanResult, String>;

    fn shred_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduShredProgress),
    ) -> Result<KuduShredResult, String>;
}

pub fn validate_shred_request(
    scan_id: &str,
    ids: &[String],
    confirmed: bool,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() || scan_id.len() > 100 {
        return Err("文件粉碎扫描会话无效，请重新扫描。".to_owned());
    }
    if !confirmed || confirmation != KUDU_FILE_SHREDDER_CONFIRMATION {
        return Err("文件粉碎未通过不可逆操作确认。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > KUDU_FILE_SHREDDER_MAX_SELECTIONS
        || ids.iter().any(String::is_empty)
    {
        return Err("文件粉碎选择无效，请重新扫描。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate_shred_request, KUDU_FILE_SHREDDER_CONFIRMATION};

    #[test]
    fn shredding_requires_exact_irreversible_confirmation_and_scan_ids() {
        let ids = vec!["opaque-id".to_owned()];
        assert!(
            validate_shred_request("scan", &ids, true, KUDU_FILE_SHREDDER_CONFIRMATION).is_ok()
        );
        assert!(
            validate_shred_request("scan", &ids, false, KUDU_FILE_SHREDDER_CONFIRMATION).is_err()
        );
        assert!(validate_shred_request("scan", &ids, true, "").is_err());
        assert!(validate_shred_request("", &ids, true, KUDU_FILE_SHREDDER_CONFIRMATION).is_err());
        assert!(
            validate_shred_request("scan", &[], true, KUDU_FILE_SHREDDER_CONFIRMATION).is_err()
        );
    }
}
