use crate::cancellation::CancellationToken;
use crate::cleanup_audit::CleanupCandidate;
use std::collections::BTreeSet;

pub const INVALID_SHORTCUT_CLEAN_CONFIRMATION: &str = "CLEAN-INVALID-SHORTCUTS";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvalidShortcutCandidate {
    pub file: CleanupCandidate,
    pub reason: String,
    pub target: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvalidShortcutScanAudit {
    pub candidates: Vec<InvalidShortcutCandidate>,
    pub scan_errors: Vec<String>,
    pub cancelled: bool,
    pub configuration_error: Option<String>,
}

pub trait InvalidShortcutScanner: Send + Sync {
    fn scan(
        &self,
        drive_roots: &[String],
        cancellation: &CancellationToken,
    ) -> InvalidShortcutScanAudit;
}

pub fn prepare_invalid_shortcut_quarantine(
    preview: &InvalidShortcutScanAudit,
    current: &InvalidShortcutScanAudit,
    selected_paths: &BTreeSet<String>,
    confirmation: &str,
) -> Result<Vec<CleanupCandidate>, String> {
    if confirmation != INVALID_SHORTCUT_CLEAN_CONFIRMATION {
        return Err("无效快捷方式隔离确认短语不匹配。".to_owned());
    }
    if preview.cancelled
        || current.cancelled
        || preview.configuration_error.is_some()
        || current.configuration_error.is_some()
    {
        return Err("快捷方式扫描或复核未完整完成；未执行隔离。".to_owned());
    }
    if selected_paths.is_empty() {
        return Err("请至少选择一个无效快捷方式。".to_owned());
    }
    selected_paths
        .iter()
        .map(|path| {
            let before = preview
                .candidates
                .iter()
                .find(|candidate| candidate.file.path == *path)
                .ok_or_else(|| "所选快捷方式不属于扫描预览候选。".to_owned())?;
            let after = current
                .candidates
                .iter()
                .find(|candidate| candidate.file.path == *path)
                .ok_or_else(|| "所选快捷方式在复扫中已不存在或已恢复有效。".to_owned())?;
            if before != after {
                return Err(format!("快捷方式在预览后发生变化，拒绝隔离：{path}"));
            }
            Ok(after.file.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        prepare_invalid_shortcut_quarantine, InvalidShortcutCandidate, InvalidShortcutScanAudit,
        INVALID_SHORTCUT_CLEAN_CONFIRMATION,
    };
    use crate::cleanup_audit::CleanupCandidate;
    use std::collections::BTreeSet;

    fn audit() -> InvalidShortcutScanAudit {
        InvalidShortcutScanAudit {
            candidates: vec![InvalidShortcutCandidate {
                file: CleanupCandidate {
                    category: "CCleanerInvalidShortcut".into(),
                    root_path: "C:\\".into(),
                    path: "C:\\bad.lnk".into(),
                    relative_path: "bad.lnk".into(),
                    byte_count: 20,
                    last_modified_unix_seconds: 10,
                },
                reason: "快捷方式文件已损坏".into(),
                target: String::new(),
                sha256: "digest".into(),
            }],
            scan_errors: vec![],
            cancelled: false,
            configuration_error: None,
        }
    }

    #[test]
    fn quarantine_requires_exact_confirmation_and_unchanged_candidates() {
        let snapshot = audit();
        let selected = BTreeSet::from(["C:\\bad.lnk".into()]);
        assert!(prepare_invalid_shortcut_quarantine(&snapshot, &snapshot, &selected, "").is_err());
        let mut changed = snapshot.clone();
        changed.candidates[0].reason = "changed".into();
        assert!(prepare_invalid_shortcut_quarantine(
            &snapshot,
            &changed,
            &selected,
            INVALID_SHORTCUT_CLEAN_CONFIRMATION
        )
        .is_err());
        assert_eq!(
            prepare_invalid_shortcut_quarantine(
                &snapshot,
                &snapshot,
                &selected,
                INVALID_SHORTCUT_CLEAN_CONFIRMATION
            )
            .unwrap(),
            [snapshot.candidates[0].file.clone()]
        );
    }

    #[test]
    fn partial_scan_allows_only_individually_revalidated_candidates() {
        let snapshot = audit();
        let mut partial = snapshot.clone();
        partial.scan_errors.push("access denied".into());
        assert!(prepare_invalid_shortcut_quarantine(
            &snapshot,
            &partial,
            &BTreeSet::from(["C:\\bad.lnk".into()]),
            INVALID_SHORTCUT_CLEAN_CONFIRMATION
        )
        .is_ok());
        assert!(prepare_invalid_shortcut_quarantine(
            &snapshot,
            &snapshot,
            &BTreeSet::from(["C:\\other.lnk".into()]),
            INVALID_SHORTCUT_CLEAN_CONFIRMATION
        )
        .is_err());
    }
}
