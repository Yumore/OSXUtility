use crate::cancellation::CancellationToken;
use crate::cleanup_audit::CleanupCandidate;
use std::collections::BTreeSet;

pub const EMPTY_DIRECTORY_CLEAN_CONFIRMATION: &str = "REMOVE-EMPTY-FOLDERS";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmptyDirectoryAudit {
    pub candidates: Vec<CleanupCandidate>,
    pub scan_errors: Vec<String>,
    pub cancelled: bool,
    pub configuration_error: Option<String>,
}

pub trait EmptyDirectoryScanner: Send + Sync {
    fn scan(&self, drive_roots: &[String], cancellation: &CancellationToken)
        -> EmptyDirectoryAudit;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EmptyDirectoryRemovalResult {
    pub removed_paths: Vec<String>,
    pub skipped_paths: Vec<String>,
    pub failures: Vec<String>,
}

pub trait EmptyDirectoryRemover: Send + Sync {
    fn remove_empty_directories(
        &self,
        candidates: &[CleanupCandidate],
    ) -> EmptyDirectoryRemovalResult;
}

pub fn prepare_empty_directory_removal(
    preview: &EmptyDirectoryAudit,
    current: &EmptyDirectoryAudit,
    selected_paths: &BTreeSet<String>,
    confirmation: &str,
) -> Result<Vec<CleanupCandidate>, String> {
    if confirmation != EMPTY_DIRECTORY_CLEAN_CONFIRMATION {
        return Err("空目录清理确认短语不匹配。".to_owned());
    }
    if preview.cancelled
        || current.cancelled
        || preview.configuration_error.is_some()
        || current.configuration_error.is_some()
    {
        return Err("空目录扫描或复核未完整完成；未执行清理。".to_owned());
    }
    if selected_paths.is_empty() {
        return Err("请至少选择一个空目录。".to_owned());
    }
    selected_paths
        .iter()
        .map(|path| {
            let before = preview
                .candidates
                .iter()
                .find(|candidate| candidate.path.eq_ignore_ascii_case(path))
                .ok_or_else(|| "所选目录不属于扫描预览候选。".to_owned())?;
            let after = current
                .candidates
                .iter()
                .find(|candidate| candidate.path.eq_ignore_ascii_case(path))
                .ok_or_else(|| "所选目录在复扫后不再为空或已不存在。".to_owned())?;
            if before != after {
                return Err(format!("所选目录在预览后发生变化，拒绝清理：{path}"));
            }
            Ok(after.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        prepare_empty_directory_removal, EmptyDirectoryAudit, EMPTY_DIRECTORY_CLEAN_CONFIRMATION,
    };
    use crate::cleanup_audit::CleanupCandidate;
    use std::collections::BTreeSet;

    fn candidate(path: &str) -> CleanupCandidate {
        CleanupCandidate {
            category: "CCleanerEmptyDirectory".into(),
            root_path: "D:\\".into(),
            path: path.into(),
            relative_path: path.trim_start_matches("D:\\").into(),
            byte_count: 0,
            last_modified_unix_seconds: 123,
        }
    }

    fn audit(candidates: Vec<CleanupCandidate>) -> EmptyDirectoryAudit {
        EmptyDirectoryAudit {
            candidates,
            scan_errors: Vec::new(),
            cancelled: false,
            configuration_error: None,
        }
    }

    #[test]
    fn removal_requires_exact_confirmation_and_unchanged_previewed_directories() {
        let item = candidate("D:\\empty");
        let preview = audit(vec![item.clone()]);
        let selected = BTreeSet::from([item.path.clone()]);
        assert!(prepare_empty_directory_removal(&preview, &preview, &selected, "").is_err());
        assert!(prepare_empty_directory_removal(
            &preview,
            &audit(vec![candidate("D:\\empty\\now-not-empty")]),
            &selected,
            EMPTY_DIRECTORY_CLEAN_CONFIRMATION
        )
        .is_err());
        assert_eq!(
            prepare_empty_directory_removal(
                &preview,
                &preview,
                &selected,
                EMPTY_DIRECTORY_CLEAN_CONFIRMATION
            )
            .expect("unchanged directory is authorized"),
            [item]
        );
    }

    #[test]
    fn partial_scan_allows_only_individually_revalidated_selected_directories() {
        let item = candidate("D:\\empty");
        let preview = audit(vec![item.clone()]);
        let mut partial = preview.clone();
        partial.scan_errors.push("access denied".into());
        assert_eq!(
            prepare_empty_directory_removal(
                &preview,
                &partial,
                &BTreeSet::from([item.path.clone()]),
                EMPTY_DIRECTORY_CLEAN_CONFIRMATION
            )
            .expect("unrelated scan errors do not invalidate this item"),
            [item]
        );
    }
}
