use crate::cancellation::CancellationToken;

pub const KUDU_LARGE_FILE_RECYCLE_CONFIRMATION: &str = "RECYCLE-SELECTED-LARGE-FILES";
pub const KUDU_LARGE_FILE_PERMANENT_CONFIRMATION: &str = "DELETE-SELECTED-LARGE-FILES";
pub const KUDU_LARGE_FILE_MAX_SELECTION: usize = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LargeFileDeleteMode {
    Recycle,
    Permanent,
}

impl LargeFileDeleteMode {
    pub fn confirmation(self) -> &'static str {
        match self {
            Self::Recycle => KUDU_LARGE_FILE_RECYCLE_CONFIRMATION,
            Self::Permanent => KUDU_LARGE_FILE_PERMANENT_CONFIRMATION,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduLargeFileEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified_unix_ms: u64,
    pub extension: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduLargeFileProgress {
    pub current_path: String,
    pub files_scanned: usize,
    pub large_files_found: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduLargeFileScanResult {
    pub scan_id: String,
    pub directory: String,
    pub files: Vec<KuduLargeFileEntry>,
    pub total_files_scanned: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduLargeFileDeleteResult {
    pub deleted_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub bytes_recovered: u64,
}

pub trait KuduLargeFileProvider: Send + Sync {
    fn scan(
        &self,
        directory: &str,
        min_size_bytes: u64,
        max_depth: usize,
        exclude_patterns: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduLargeFileProgress),
    ) -> Result<KuduLargeFileScanResult, String>;

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: LargeFileDeleteMode,
        confirmation: &str,
    ) -> Result<KuduLargeFileDeleteResult, String>;

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn validate_large_file_delete(
    scan_id: &str,
    ids: &[String],
    mode: LargeFileDeleteMode,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() {
        return Err("大文件扫描会话无效。".to_owned());
    }
    if confirmation != mode.confirmation() {
        return Err("大文件删除确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > KUDU_LARGE_FILE_MAX_SELECTION
        || ids.iter().any(String::is_empty)
    {
        return Err("大文件选择无效。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        validate_large_file_delete, LargeFileDeleteMode, KUDU_LARGE_FILE_MAX_SELECTION,
        KUDU_LARGE_FILE_PERMANENT_CONFIRMATION, KUDU_LARGE_FILE_RECYCLE_CONFIRMATION,
    };

    #[test]
    fn delete_modes_require_distinct_exact_confirmation_and_bounded_selection() {
        let ids = vec!["opaque-id".to_owned()];
        assert!(validate_large_file_delete(
            "scan",
            &ids,
            LargeFileDeleteMode::Recycle,
            KUDU_LARGE_FILE_RECYCLE_CONFIRMATION
        )
        .is_ok());
        assert!(validate_large_file_delete(
            "scan",
            &ids,
            LargeFileDeleteMode::Permanent,
            KUDU_LARGE_FILE_PERMANENT_CONFIRMATION
        )
        .is_ok());
        assert!(validate_large_file_delete(
            "scan",
            &ids,
            LargeFileDeleteMode::Permanent,
            KUDU_LARGE_FILE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_large_file_delete(
            "scan",
            &vec!["id".to_owned(); KUDU_LARGE_FILE_MAX_SELECTION + 1],
            LargeFileDeleteMode::Recycle,
            KUDU_LARGE_FILE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_large_file_delete(
            "",
            &ids,
            LargeFileDeleteMode::Recycle,
            KUDU_LARGE_FILE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_large_file_delete(
            "scan",
            &[],
            LargeFileDeleteMode::Recycle,
            KUDU_LARGE_FILE_RECYCLE_CONFIRMATION
        )
        .is_err());
    }
}
