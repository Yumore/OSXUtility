use crate::cancellation::CancellationToken;
use crate::cleanup_audit::CleanupCandidate;
use std::collections::BTreeSet;

pub const DUPLICATE_CLEAN_CONFIRMATION: &str = "CLEAN-DUPLICATE-FILES";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicateFileGroup {
    pub byte_count: u64,
    pub sha256: String,
    pub retained: CleanupCandidate,
    pub duplicates: Vec<CleanupCandidate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicateFileScanAudit {
    pub groups: Vec<DuplicateFileGroup>,
    pub scan_errors: Vec<String>,
    pub cancelled: bool,
    pub configuration_error: Option<String>,
}

pub trait DuplicateFileScanner: Send + Sync {
    fn scan(
        &self,
        drive_roots: &[String],
        cancellation: &CancellationToken,
    ) -> DuplicateFileScanAudit;
}

pub fn prepare_duplicate_file_quarantine(
    preview: &DuplicateFileScanAudit,
    current: &DuplicateFileScanAudit,
    selected_paths: &BTreeSet<String>,
    confirmation: &str,
) -> Result<Vec<CleanupCandidate>, String> {
    if confirmation != DUPLICATE_CLEAN_CONFIRMATION {
        return Err("重复文件隔离确认短语不匹配。".to_owned());
    }
    if preview.cancelled
        || current.cancelled
        || preview.configuration_error.is_some()
        || current.configuration_error.is_some()
    {
        return Err("重复文件扫描或复核未完整完成；未执行隔离。".to_owned());
    }
    if selected_paths.is_empty() {
        return Err("请至少选择一个重复文件副本。".to_owned());
    }
    let mut selected = Vec::with_capacity(selected_paths.len());
    for path in selected_paths {
        let before = preview
            .groups
            .iter()
            .flat_map(|group| &group.duplicates)
            .find(|candidate| candidate.path == *path)
            .ok_or_else(|| "所选文件不属于扫描预览中的重复副本。".to_owned())?;
        let after_group = current
            .groups
            .iter()
            .find(|group| {
                group
                    .duplicates
                    .iter()
                    .any(|candidate| candidate.path == *path)
            })
            .ok_or_else(|| "所选文件在复扫中已不再是重复副本。".to_owned())?;
        let before_group = preview
            .groups
            .iter()
            .find(|group| {
                group
                    .duplicates
                    .iter()
                    .any(|candidate| candidate.path == *path)
            })
            .expect("preview duplicate candidate is in a group");
        if before_group != after_group
            || after_group
                .duplicates
                .iter()
                .find(|candidate| candidate.path == *path)
                != Some(before)
        {
            return Err(format!("重复文件组在预览后发生变化；未执行隔离：{path}"));
        }
        selected.push(
            after_group
                .duplicates
                .iter()
                .find(|candidate| candidate.path == *path)
                .expect("selected path was checked")
                .clone(),
        );
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::{
        prepare_duplicate_file_quarantine, DuplicateFileGroup, DuplicateFileScanAudit,
        DUPLICATE_CLEAN_CONFIRMATION,
    };
    use crate::cleanup_audit::CleanupCandidate;
    use std::collections::BTreeSet;

    fn candidate(path: &str) -> CleanupCandidate {
        CleanupCandidate {
            category: "CCleanerDuplicate".into(),
            root_path: "C:\\".into(),
            path: path.into(),
            relative_path: path.into(),
            byte_count: 3,
            last_modified_unix_seconds: 1,
        }
    }
    fn audit() -> DuplicateFileScanAudit {
        DuplicateFileScanAudit {
            groups: vec![DuplicateFileGroup {
                byte_count: 3,
                sha256: "abc".into(),
                retained: candidate("C:\\keep"),
                duplicates: vec![candidate("C:\\copy")],
            }],
            scan_errors: vec![],
            cancelled: false,
            configuration_error: None,
        }
    }

    #[test]
    fn quarantine_requires_confirmation_and_identical_full_rescan() {
        let snapshot = audit();
        let selected = BTreeSet::from(["C:\\copy".into()]);
        assert!(prepare_duplicate_file_quarantine(&snapshot, &snapshot, &selected, "").is_err());
        let mut changed = snapshot.clone();
        changed.groups[0].sha256 = "changed".into();
        assert!(prepare_duplicate_file_quarantine(
            &snapshot,
            &changed,
            &selected,
            DUPLICATE_CLEAN_CONFIRMATION
        )
        .is_err());
        assert_eq!(
            prepare_duplicate_file_quarantine(
                &snapshot,
                &snapshot,
                &selected,
                DUPLICATE_CLEAN_CONFIRMATION
            )
            .unwrap(),
            snapshot.groups[0].duplicates
        );
    }

    #[test]
    fn retained_copy_and_unlisted_paths_cannot_be_quarantined() {
        let snapshot = audit();
        for path in ["C:\\keep", "C:\\other"] {
            assert!(prepare_duplicate_file_quarantine(
                &snapshot,
                &snapshot,
                &BTreeSet::from([path.into()]),
                DUPLICATE_CLEAN_CONFIRMATION
            )
            .is_err());
        }
    }

    #[test]
    fn partial_scan_allows_only_identical_selected_groups() {
        let snapshot = audit();
        let mut partial = snapshot.clone();
        partial.scan_errors.push("访问被拒绝".into());
        assert!(prepare_duplicate_file_quarantine(
            &snapshot,
            &partial,
            &BTreeSet::from(["C:\\copy".into()]),
            DUPLICATE_CLEAN_CONFIRMATION
        )
        .is_ok());
    }
}
