use crate::cancellation::CancellationToken;
use std::collections::HashSet;

pub const CCLEANER_SPACE_MAX_RESULTS: usize = 200;
pub const CCLEANER_SPACE_MAX_SELECTION: usize = 200;
pub const CCLEANER_SPACE_RECYCLE_CONFIRMATION: &str = "MOVE SELECTED SPACE ITEMS TO RECYCLE BIN";
pub const CCLEANER_SPACE_PERMANENT_CONFIRMATION: &str = "PERMANENTLY DELETE SELECTED SPACE ITEMS";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SpaceDeleteMode {
    #[default]
    Recycle,
    Permanent,
}

impl SpaceDeleteMode {
    pub const fn confirmation(self) -> &'static str {
        match self {
            Self::Recycle => CCLEANER_SPACE_RECYCLE_CONFIRMATION,
            Self::Permanent => CCLEANER_SPACE_PERMANENT_CONFIRMATION,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceItemKind {
    File,
    Directory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpaceScanOptions {
    pub min_size_bytes: u64,
    /// Zero means unlimited, though the Windows provider still enforces its hard safety cap.
    pub limit: usize,
}

impl Default for SpaceScanOptions {
    fn default() -> Self {
        Self {
            min_size_bytes: 100 * 1024 * 1024,
            limit: CCLEANER_SPACE_MAX_RESULTS,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceCandidate {
    pub id: String,
    pub root: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub root_total_bytes: u64,
    pub percent_of_root: f64,
    pub kind: SpaceItemKind,
    pub actionable: bool,
    pub action_block_reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpaceScanProgress {
    pub current_root: String,
    pub scanned_entries: usize,
    pub candidates_found: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpaceScanIssue {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceScanResult {
    pub scan_id: String,
    pub roots: Vec<String>,
    pub candidates: Vec<SpaceCandidate>,
    pub scanned_entries: usize,
    pub skipped_entries: usize,
    pub total_bytes: u64,
    pub errors: Vec<SpaceScanIssue>,
    pub errors_truncated: usize,
    pub limited: bool,
    pub cancelled: bool,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpaceDeleteProgress {
    pub completed: usize,
    pub total: usize,
    pub current_path: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SpaceDeleteResult {
    pub recycled_ids: Vec<String>,
    pub permanently_deleted_ids: Vec<String>,
    /// Candidates whose contents changed before a later per-node operation failed.
    /// The UI must rescan these paths before presenting a new cleanup decision.
    pub partially_changed_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

pub trait CCleanerSpaceUsageProvider: Send + Sync {
    /// Returns available local drive roots. The UI selects C: by default when present.
    fn available_roots(&self) -> Vec<String>;

    fn scan(
        &self,
        roots: &[String],
        options: &SpaceScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(SpaceScanProgress),
    ) -> Result<SpaceScanResult, String>;

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: SpaceDeleteMode,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(SpaceDeleteProgress),
    ) -> Result<SpaceDeleteResult, String>;

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn validate_space_delete_request(
    scan_id: &str,
    ids: &[String],
    mode: SpaceDeleteMode,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.trim().is_empty() {
        return Err("空间占用扫描会话无效。".to_owned());
    }
    if confirmation != mode.confirmation() {
        return Err("空间清理确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > CCLEANER_SPACE_MAX_SELECTION
        || ids.iter().any(|id| id.trim().is_empty())
    {
        return Err("空间占用项目选择无效。".to_owned());
    }
    let unique = ids.iter().collect::<HashSet<_>>();
    if unique.len() != ids.len() {
        return Err("空间占用项目选择包含重复项。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        validate_space_delete_request, SpaceDeleteMode, SpaceScanOptions,
        CCLEANER_SPACE_MAX_SELECTION, CCLEANER_SPACE_PERMANENT_CONFIRMATION,
        CCLEANER_SPACE_RECYCLE_CONFIRMATION,
    };

    #[test]
    fn defaults_match_legacy_space_scan_controls() {
        let options = SpaceScanOptions::default();
        assert_eq!(options.min_size_bytes, 100 * 1024 * 1024);
        assert_eq!(options.limit, 200);
        assert_eq!(SpaceDeleteMode::default(), SpaceDeleteMode::Recycle);
    }

    #[test]
    fn delete_requires_mode_specific_confirmation_and_bounded_unique_ids() {
        let ids = vec!["item-1".to_owned()];
        assert!(validate_space_delete_request(
            "scan",
            &ids,
            SpaceDeleteMode::Recycle,
            CCLEANER_SPACE_RECYCLE_CONFIRMATION
        )
        .is_ok());
        assert!(validate_space_delete_request(
            "scan",
            &ids,
            SpaceDeleteMode::Permanent,
            CCLEANER_SPACE_PERMANENT_CONFIRMATION
        )
        .is_ok());
        assert!(validate_space_delete_request(
            "scan",
            &ids,
            SpaceDeleteMode::Recycle,
            CCLEANER_SPACE_PERMANENT_CONFIRMATION
        )
        .is_err());
        assert!(validate_space_delete_request(
            "scan",
            &vec!["item".to_owned(); CCLEANER_SPACE_MAX_SELECTION + 1],
            SpaceDeleteMode::Recycle,
            CCLEANER_SPACE_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_space_delete_request(
            "scan",
            &["item".to_owned(), "item".to_owned()],
            SpaceDeleteMode::Recycle,
            CCLEANER_SPACE_RECYCLE_CONFIRMATION
        )
        .is_err());
    }
}
