use crate::cancellation::CancellationToken;

pub const KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION: &str = "RECYCLE-EMPTY-FOLDERS";
pub const KUDU_EMPTY_FOLDER_PERMANENT_CONFIRMATION: &str = "DELETE-EMPTY-FOLDERS";
pub const KUDU_EMPTY_FOLDER_MAX_SELECTION: usize = 10_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmptyFolderDeleteMode {
    Recycle,
    Permanent,
}

impl EmptyFolderDeleteMode {
    pub fn confirmation(self) -> &'static str {
        match self {
            Self::Recycle => KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION,
            Self::Permanent => KUDU_EMPTY_FOLDER_PERMANENT_CONFIRMATION,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduEmptyFolderEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub depth: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduEmptyFolderProgress {
    pub current_path: String,
    pub folders_scanned: usize,
    pub empty_found: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduEmptyFolderScanResult {
    pub scan_id: String,
    pub directory: String,
    pub folders: Vec<KuduEmptyFolderEntry>,
    pub total_folders_scanned: usize,
    pub duration_ms: u64,
    pub limited: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduEmptyFolderDeleteResult {
    pub deleted_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
}

pub trait KuduEmptyFolderProvider: Send + Sync {
    fn scan(
        &self,
        directory: &str,
        max_depth: usize,
        exclude_patterns: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduEmptyFolderProgress),
    ) -> Result<KuduEmptyFolderScanResult, String>;

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: EmptyFolderDeleteMode,
        confirmation: &str,
    ) -> Result<KuduEmptyFolderDeleteResult, String>;

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn validate_empty_folder_delete(
    scan_id: &str,
    ids: &[String],
    mode: EmptyFolderDeleteMode,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() {
        return Err("空文件夹扫描会话无效。".to_owned());
    }
    if confirmation != mode.confirmation() {
        return Err("空文件夹删除确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > KUDU_EMPTY_FOLDER_MAX_SELECTION
        || ids.iter().any(String::is_empty)
    {
        return Err("空文件夹选择无效。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        validate_empty_folder_delete, EmptyFolderDeleteMode,
        KUDU_EMPTY_FOLDER_PERMANENT_CONFIRMATION, KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION,
    };

    #[test]
    fn delete_modes_require_their_own_exact_confirmation() {
        let ids = vec!["opaque-id".to_owned()];
        assert!(validate_empty_folder_delete(
            "scan",
            &ids,
            EmptyFolderDeleteMode::Recycle,
            KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION
        )
        .is_ok());
        assert!(validate_empty_folder_delete(
            "scan",
            &ids,
            EmptyFolderDeleteMode::Permanent,
            KUDU_EMPTY_FOLDER_PERMANENT_CONFIRMATION
        )
        .is_ok());
        assert!(validate_empty_folder_delete(
            "scan",
            &ids,
            EmptyFolderDeleteMode::Permanent,
            KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(
            validate_empty_folder_delete("", &ids, EmptyFolderDeleteMode::Recycle, "").is_err()
        );
        assert!(validate_empty_folder_delete(
            "scan",
            &[],
            EmptyFolderDeleteMode::Recycle,
            KUDU_EMPTY_FOLDER_RECYCLE_CONFIRMATION
        )
        .is_err());
    }
}
