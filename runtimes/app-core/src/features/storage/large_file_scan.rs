use crate::cancellation::CancellationToken;
use crate::cleanup_audit::CleanupCandidate;
use std::collections::BTreeSet;

pub const LARGE_FILE_CLEAN_CONFIRMATION: &str = "CLEAN-LARGE-FILES";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LargeFileScanRequest {
    pub minimum_size_bytes: u64,
    pub result_limit: usize,
    pub skip_optional_images: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LargeFileScanAudit {
    pub candidates: Vec<CleanupCandidate>,
    pub scan_errors: Vec<String>,
    pub cancelled: bool,
    pub configuration_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LargeFileScanProgress {
    pub entries_scanned: u64,
}

pub trait LargeFileScanner: Send + Sync {
    fn scan(
        &self,
        drive_roots: &[String],
        request: &LargeFileScanRequest,
        cancellation: &CancellationToken,
    ) -> LargeFileScanAudit;

    fn scan_with_progress(
        &self,
        drive_roots: &[String],
        request: &LargeFileScanRequest,
        cancellation: &CancellationToken,
        on_progress: &dyn Fn(LargeFileScanProgress),
    ) -> LargeFileScanAudit {
        let _ = on_progress;
        self.scan(drive_roots, request, cancellation)
    }
}

pub fn validate_large_file_scan_request(request: &LargeFileScanRequest) -> Result<(), String> {
    if request.minimum_size_bytes == 0 {
        return Err("大文件最小大小必须大于零。".to_owned());
    }
    if !(1..=2_000).contains(&request.result_limit) {
        return Err("大文件扫描上限必须在 1 到 2000 项之间。".to_owned());
    }
    Ok(())
}

pub fn should_skip_large_file(path: &str, skip_optional_images: bool) -> bool {
    let path = std::path::Path::new(path);
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let extension = path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension == "sys" {
        return true;
    }
    if !skip_optional_images {
        return false;
    }
    matches!(
        name.as_str(),
        "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "memory.dmp"
    ) || matches!(
        extension.as_str(),
        "vhd" | "vhdx" | "avhd" | "avhdx" | "vmdk" | "vdi" | "qcow" | "qcow2" | "ova" | "ovf"
    )
}

pub fn prepare_large_file_quarantine(
    preview: &LargeFileScanAudit,
    current: &LargeFileScanAudit,
    selected_paths: &BTreeSet<String>,
    confirmation: &str,
) -> Result<Vec<CleanupCandidate>, String> {
    if confirmation != LARGE_FILE_CLEAN_CONFIRMATION {
        return Err("大文件隔离确认短语不匹配。".to_owned());
    }
    if preview.cancelled
        || current.cancelled
        || preview.configuration_error.is_some()
        || current.configuration_error.is_some()
    {
        return Err("大文件扫描或复核未完整完成；未执行隔离。".to_owned());
    }
    if !same_candidate_snapshot(&preview.candidates, &current.candidates) {
        return Err("大文件候选在预览后发生变化；未执行，请重新扫描。".to_owned());
    }
    if selected_paths.is_empty() {
        return Err("请至少选择一个大文件候选。".to_owned());
    }
    let mut selected = Vec::with_capacity(selected_paths.len());
    for path in selected_paths {
        let Some(candidate) = current
            .candidates
            .iter()
            .find(|candidate| candidate.path == *path)
        else {
            return Err("所选大文件不属于当前复核候选；未执行隔离。".to_owned());
        };
        selected.push(candidate.clone());
    }
    Ok(selected)
}

fn same_candidate_snapshot(expected: &[CleanupCandidate], actual: &[CleanupCandidate]) -> bool {
    let mut expected = expected.to_vec();
    let mut actual = actual.to_vec();
    expected.sort_by_key(|candidate| candidate.path.to_lowercase());
    actual.sort_by_key(|candidate| candidate.path.to_lowercase());
    expected == actual
}

#[cfg(test)]
mod tests {
    use super::{
        prepare_large_file_quarantine, should_skip_large_file, validate_large_file_scan_request,
        LargeFileScanAudit, LargeFileScanRequest, LARGE_FILE_CLEAN_CONFIRMATION,
    };
    use crate::cleanup_audit::CleanupCandidate;
    use std::collections::BTreeSet;

    #[test]
    fn scan_request_enforces_positive_size_and_bounded_result_limit() {
        let valid = LargeFileScanRequest {
            minimum_size_bytes: 500 * 1024 * 1024,
            result_limit: 200,
            skip_optional_images: true,
        };
        assert!(validate_large_file_scan_request(&valid).is_ok());
        assert!(validate_large_file_scan_request(&LargeFileScanRequest {
            minimum_size_bytes: 0,
            ..valid.clone()
        })
        .is_err());
        assert!(validate_large_file_scan_request(&LargeFileScanRequest {
            result_limit: 2_001,
            ..valid
        })
        .is_err());
    }

    #[test]
    fn excludes_system_drivers_and_optionally_virtual_disk_images() {
        assert!(should_skip_large_file(
            "C:\\Windows\\system32\\driver.sys",
            false
        ));
        assert!(should_skip_large_file("C:\\VM\\disk.vhdx", true));
        assert!(!should_skip_large_file("C:\\VM\\disk.vhdx", false));
        assert!(should_skip_large_file("C:\\pagefile.sys", false));
        assert!(!should_skip_large_file("C:\\archive.zip", true));
    }

    fn candidate(path: &str, size: u64) -> CleanupCandidate {
        CleanupCandidate {
            category: "CCleanerLargeFile".to_owned(),
            root_path: "C:\\".to_owned(),
            path: path.to_owned(),
            relative_path: path.trim_start_matches("C:\\").to_owned(),
            byte_count: size,
            last_modified_unix_seconds: 100,
        }
    }

    fn audit(candidates: Vec<CleanupCandidate>) -> LargeFileScanAudit {
        LargeFileScanAudit {
            candidates,
            scan_errors: Vec::new(),
            cancelled: false,
            configuration_error: None,
        }
    }

    #[test]
    fn quarantine_requires_exact_confirmation_and_identical_rescan() {
        let item = candidate("C:\\large.bin", 100);
        let preview = audit(vec![item.clone()]);
        let selected = BTreeSet::from([item.path.clone()]);
        assert!(prepare_large_file_quarantine(&preview, &preview, &selected, "").is_err());
        assert!(prepare_large_file_quarantine(
            &preview,
            &audit(vec![candidate("C:\\large.bin", 101)]),
            &selected,
            LARGE_FILE_CLEAN_CONFIRMATION
        )
        .is_err());
    }

    #[test]
    fn quarantine_returns_only_selected_candidates_and_rejects_unknown_paths() {
        let first = candidate("C:\\large-a.bin", 100);
        let second = candidate("C:\\large-b.bin", 200);
        let preview = audit(vec![first.clone(), second.clone()]);
        let selected = BTreeSet::from([first.path.clone()]);
        assert_eq!(
            prepare_large_file_quarantine(
                &preview,
                &preview,
                &selected,
                LARGE_FILE_CLEAN_CONFIRMATION
            )
            .expect("selected candidate remains valid"),
            std::slice::from_ref(&first)
        );
        assert!(prepare_large_file_quarantine(
            &preview,
            &preview,
            &BTreeSet::from(["C:\\unlisted.bin".to_owned()]),
            LARGE_FILE_CLEAN_CONFIRMATION
        )
        .is_err());
        assert_eq!(preview.candidates, [first, second]);
    }
}
