use crate::cancellation::CancellationToken;

pub const KUDU_DUPLICATE_RECYCLE_CONFIRMATION: &str = "RECYCLE-SELECTED-DUPLICATES";
pub const KUDU_DUPLICATE_PERMANENT_CONFIRMATION: &str = "DELETE-SELECTED-DUPLICATES";
pub const KUDU_DUPLICATE_MAX_SELECTION: usize = 500;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDuplicateScanOptions {
    pub min_file_size: u64,
    pub max_file_size: Option<u64>,
    pub exclude_patterns: Vec<String>,
    pub extension_filter: Vec<String>,
    pub max_depth: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDuplicateFile {
    pub id: String,
    pub path: String,
    pub size: u64,
    pub modified_unix_ms: u64,
    pub hard_linked: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDuplicateGroup {
    pub id: String,
    pub short_hash: String,
    pub full_hash: String,
    pub file_size: u64,
    pub files: Vec<KuduDuplicateFile>,
    pub reclaimable_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDuplicateScanProgress {
    pub phase: String,
    pub current_path: String,
    pub files_scanned: usize,
    pub duplicates_found: usize,
    pub reclaimable_bytes: u64,
    pub progress_percent: u8,
    pub files_to_hash: Option<usize>,
    pub files_hashed: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDuplicateScanResult {
    pub scan_id: String,
    pub groups: Vec<KuduDuplicateGroup>,
    pub total_duplicates: usize,
    pub total_reclaimable_bytes: u64,
    pub total_files_scanned: usize,
    pub duration_ms: u64,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduDuplicateDeleteMode {
    Recycle,
    Permanent,
}

impl KuduDuplicateDeleteMode {
    pub fn confirmation(self) -> &'static str {
        match self {
            Self::Recycle => KUDU_DUPLICATE_RECYCLE_CONFIRMATION,
            Self::Permanent => KUDU_DUPLICATE_PERMANENT_CONFIRMATION,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduDuplicateDeleteResult {
    pub deleted_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub bytes_recovered: u64,
}

pub trait KuduDuplicateProvider: Send + Sync {
    fn scan(
        &self,
        directory: &str,
        options: &KuduDuplicateScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDuplicateScanProgress),
    ) -> Result<KuduDuplicateScanResult, String>;

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: KuduDuplicateDeleteMode,
        confirmation: &str,
    ) -> Result<KuduDuplicateDeleteResult, String>;

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn validate_duplicate_delete(
    scan_id: &str,
    ids: &[String],
    mode: KuduDuplicateDeleteMode,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() {
        return Err("重复文件扫描会话无效。".to_owned());
    }
    if confirmation != mode.confirmation() {
        return Err("重复文件删除确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > KUDU_DUPLICATE_MAX_SELECTION
        || ids.iter().any(String::is_empty)
    {
        return Err("重复文件选择无效。".to_owned());
    }
    Ok(())
}

pub fn validate_duplicate_options(options: &KuduDuplicateScanOptions) -> Result<(), String> {
    if options.min_file_size > 10 * 1024 * 1024 * 1024 * 1024
        || options.max_file_size.is_some_and(|maximum| {
            maximum == 0
                || maximum < options.min_file_size
                || maximum > 10 * 1024 * 1024 * 1024 * 1024
        })
    {
        return Err("文件大小过滤范围无效。".to_owned());
    }
    if !(1..=50).contains(&options.max_depth) {
        return Err("扫描深度必须在 1 到 50 之间。".to_owned());
    }
    if options.exclude_patterns.len() > 256 || options.extension_filter.len() > 256 {
        return Err("排除项或扩展名过滤器过多。".to_owned());
    }
    if options
        .exclude_patterns
        .iter()
        .any(|pattern| pattern.trim().is_empty() || pattern.len() > 260)
        || options
            .extension_filter
            .iter()
            .any(|extension| extension.len() > 32 || extension.contains(['\\', '/']))
    {
        return Err("排除项或扩展名格式无效。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        validate_duplicate_delete, validate_duplicate_options, KuduDuplicateDeleteMode,
        KuduDuplicateScanOptions, KUDU_DUPLICATE_MAX_SELECTION,
        KUDU_DUPLICATE_PERMANENT_CONFIRMATION, KUDU_DUPLICATE_RECYCLE_CONFIRMATION,
    };

    #[test]
    fn deletion_requires_exact_mode_phrase_and_bounded_selection() {
        let ids = vec!["opaque-id".to_owned()];
        assert!(validate_duplicate_delete(
            "scan",
            &ids,
            KuduDuplicateDeleteMode::Recycle,
            KUDU_DUPLICATE_RECYCLE_CONFIRMATION
        )
        .is_ok());
        assert!(validate_duplicate_delete(
            "scan",
            &ids,
            KuduDuplicateDeleteMode::Permanent,
            KUDU_DUPLICATE_PERMANENT_CONFIRMATION
        )
        .is_ok());
        assert!(validate_duplicate_delete(
            "",
            &ids,
            KuduDuplicateDeleteMode::Recycle,
            KUDU_DUPLICATE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_duplicate_delete(
            "scan",
            &[],
            KuduDuplicateDeleteMode::Recycle,
            KUDU_DUPLICATE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_duplicate_delete(
            "scan",
            &vec!["id".to_owned(); KUDU_DUPLICATE_MAX_SELECTION + 1],
            KuduDuplicateDeleteMode::Recycle,
            KUDU_DUPLICATE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_duplicate_delete(
            "scan",
            &ids,
            KuduDuplicateDeleteMode::Permanent,
            KUDU_DUPLICATE_RECYCLE_CONFIRMATION
        )
        .is_err());
    }

    #[test]
    fn scan_options_bound_depth_sizes_and_filter_inputs() {
        let valid = KuduDuplicateScanOptions {
            min_file_size: 102_400,
            max_file_size: Some(5_368_709_120),
            exclude_patterns: vec!["node_modules".to_owned()],
            extension_filter: vec![".pdf".to_owned()],
            max_depth: 20,
        };
        assert!(validate_duplicate_options(&valid).is_ok());
        assert!(validate_duplicate_options(&KuduDuplicateScanOptions {
            max_depth: 51,
            ..valid.clone()
        })
        .is_err());
        assert!(validate_duplicate_options(&KuduDuplicateScanOptions {
            max_file_size: Some(1),
            ..valid.clone()
        })
        .is_err());
        assert!(validate_duplicate_options(&KuduDuplicateScanOptions {
            exclude_patterns: vec![" ".to_owned()],
            ..valid.clone()
        })
        .is_err());
        assert!(validate_duplicate_options(&KuduDuplicateScanOptions {
            extension_filter: vec!["../x".to_owned()],
            ..valid
        })
        .is_err());
    }
}
