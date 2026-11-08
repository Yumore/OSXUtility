use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::collections::BTreeMap;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessSnapshot {
    pub process_id: u32,
    pub name: String,
    pub start_time_ticks: Option<u64>,
    pub image_path: Option<String>,
    pub parent_process_id: Option<u32>,
    pub cpu_time_ticks: Option<u64>,
    pub private_bytes: Option<u64>,
    pub working_set_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignatureStatus {
    Valid,
    NotSigned,
    HashMismatch,
    NotTrusted,
    Unknown,
}

impl SignatureStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "Valid",
            Self::NotSigned => "NotSigned",
            Self::HashMismatch => "HashMismatch",
            Self::NotTrusted => "NotTrusted",
            Self::Unknown => "Unknown",
        }
    }

    pub fn candidate_eligible(self) -> bool {
        matches!(
            self,
            Self::NotSigned | Self::HashMismatch | Self::NotTrusted
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessSignature {
    pub status: SignatureStatus,
    pub message: String,
    pub file_hash: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighResourceCandidate {
    pub process_id: u32,
    pub name: String,
    pub start_time_ticks: u64,
    pub image_path: String,
    pub parent_process_id: Option<u32>,
    pub cpu_percent: f64,
    pub private_bytes: Option<u64>,
    pub signature: ProcessSignature,
    pub candidate_eligible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighResourceCandidateGroup {
    pub parent_directory: String,
    pub candidates: Vec<HighResourceCandidate>,
}

pub fn group_high_resource_candidates(
    candidates: &[HighResourceCandidate],
) -> Vec<HighResourceCandidateGroup> {
    let mut groups = BTreeMap::<String, HighResourceCandidateGroup>::new();
    for candidate in candidates {
        let parent_directory = candidate
            .image_path
            .rfind(['\\', '/'])
            .map(|index| {
                let parent = &candidate.image_path[..index];
                if parent.is_empty() || parent.ends_with(':') {
                    candidate.image_path[..=index].to_owned()
                } else {
                    parent.to_owned()
                }
            })
            .filter(|parent| !parent.trim().is_empty());
        let Some(parent_directory) = parent_directory else {
            continue;
        };
        let key = parent_directory
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase();
        if key.is_empty() {
            continue;
        }
        groups
            .entry(key)
            .or_insert_with(|| HighResourceCandidateGroup {
                parent_directory,
                candidates: Vec::new(),
            })
            .candidates
            .push(candidate.clone());
    }
    groups.into_values().collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessDirectoryItemPreview {
    pub relative_path: String,
    pub is_directory: bool,
    pub is_reparse_point: bool,
    pub length: u64,
    pub attributes: u32,
    pub last_write_time_ticks: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessDirectoryPreview {
    pub image_path: String,
    pub parent_directory: String,
    pub items: Vec<ProcessDirectoryItemPreview>,
    pub file_count: usize,
    pub directory_count: usize,
    pub total_bytes: u64,
    pub protected: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessPersistenceKind {
    RegistryValue,
    StartupShortcut,
    Service,
    ScheduledTask,
}

impl ProcessPersistenceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RegistryValue => "注册表启动项",
            Self::StartupShortcut => "启动快捷方式",
            Self::Service => "Windows 服务",
            Self::ScheduledTask => "计划任务",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessPersistenceReference {
    pub process_id: u32,
    pub image_path: String,
    pub kind: ProcessPersistenceKind,
    pub location: String,
    pub name: String,
    pub resolved_target: String,
    pub fingerprint: String,
    pub removable: bool,
}

pub fn same_directory_snapshot(
    left: &ProcessDirectoryPreview,
    right: &ProcessDirectoryPreview,
) -> bool {
    left.parent_directory
        .eq_ignore_ascii_case(&right.parent_directory)
        && left.items == right.items
        && left.file_count == right.file_count
        && left.directory_count == right.directory_count
        && left.total_bytes == right.total_bytes
        && left.protected == right.protected
}

pub trait ProcessRemediationProvider: Send + Sync {
    fn preview(
        &self,
        image_path: &str,
        tool_root: &str,
        cancellation: &CancellationToken,
    ) -> Result<ProcessDirectoryPreview, AppError>;

    fn persistence_references(
        &self,
        process_id: u32,
        image_path: &str,
        cancellation: &CancellationToken,
    ) -> Result<Vec<ProcessPersistenceReference>, AppError>;

    fn terminate_candidate(
        &self,
        candidate: &HighResourceCandidate,
        tool_root: &str,
    ) -> Result<(), AppError>;

    fn remove_persistence_reference(
        &self,
        reference: &ProcessPersistenceReference,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError>;

    fn remove_parent_directory(
        &self,
        preview: &ProcessDirectoryPreview,
        tool_root: &str,
        confirmed_process_ids: &[u32],
    ) -> Result<(), AppError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HighResourceScanRequest {
    pub cpu_sample_seconds: u32,
    pub cpu_threshold_percent: u8,
    pub private_memory_threshold_percent: u8,
    pub cancel_file: Option<String>,
}

impl Default for HighResourceScanRequest {
    fn default() -> Self {
        Self {
            cpu_sample_seconds: 15,
            cpu_threshold_percent: 40,
            private_memory_threshold_percent: 20,
            cancel_file: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HighResourceScanStatus {
    Success,
    Partial,
    Cancelled,
}

impl HighResourceScanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HighResourceScanResult {
    pub status: HighResourceScanStatus,
    pub candidates: Vec<HighResourceCandidate>,
    pub sample_milliseconds: u128,
    pub message: String,
}

pub trait HighResourceProcessProvider: Send + Sync {
    fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError>;
    fn logical_processor_count(&self) -> Result<u32, AppError>;
    fn physical_memory_bytes(&self) -> Result<u64, AppError>;
    fn verify_signature(&self, image_path: &str) -> ProcessSignature;
}

pub trait HighResourceProcessScanner: Send + Sync {
    fn scan(&self, request: &HighResourceScanRequest) -> Result<HighResourceScanResult, AppError>;
    fn cancel(&self) -> Result<(), AppError>;
}

pub fn run_high_resource_process_check(
    provider: &dyn HighResourceProcessProvider,
    request: &HighResourceScanRequest,
    cancellation: &CancellationToken,
) -> Result<HighResourceScanResult, AppError> {
    validate_request(request)?;
    let started = Instant::now();
    if cancellation.is_cancelled() || cancel_file_exists(request.cancel_file.as_deref()) {
        return Ok(cancelled_result(started));
    }
    let before = provider.snapshot()?;
    let sampling_started = Instant::now();
    if wait_for_sample(request, cancellation, sampling_started) {
        return Ok(cancelled_result(started));
    }
    let after = provider.snapshot()?;
    if cancellation.is_cancelled() || cancel_file_exists(request.cancel_file.as_deref()) {
        return Ok(cancelled_result(started));
    }
    let cpu_count = provider.logical_processor_count()?.max(1);
    let total_memory = provider.physical_memory_bytes()?;
    if total_memory == 0 {
        return Err(AppError::new("物理内存总量为零，无法计算私有内存阈值。"));
    }
    let elapsed = sampling_started.elapsed().as_secs_f64();
    let memory_threshold =
        total_memory.saturating_mul(u64::from(request.private_memory_threshold_percent)) / 100;
    let after_by_id = after
        .into_iter()
        .map(|process| (process.process_id, process))
        .collect::<BTreeMap<_, _>>();
    let mut candidates = Vec::new();
    for initial in before {
        if cancellation.is_cancelled() || cancel_file_exists(request.cancel_file.as_deref()) {
            return Ok(cancelled_result(started));
        }
        let Some(current) = after_by_id.get(&initial.process_id) else {
            continue;
        };
        let (Some(initial_start), Some(current_start), Some(initial_path), Some(current_path)) = (
            initial.start_time_ticks,
            current.start_time_ticks,
            initial.image_path.as_deref(),
            current.image_path.as_deref(),
        ) else {
            continue;
        };
        if initial_start != current_start
            || !initial_path.eq_ignore_ascii_case(current_path)
            || (current.cpu_time_ticks.is_none() && current.private_bytes.is_none())
        {
            continue;
        }
        let cpu_percent = match (initial.cpu_time_ticks, current.cpu_time_ticks) {
            (Some(before_ticks), Some(after_ticks)) if elapsed > 0.0 => {
                let delta = after_ticks.saturating_sub(before_ticks) as f64 / 10_000_000.0;
                (delta / elapsed / f64::from(cpu_count) * 100.0).max(0.0)
            }
            _ => 0.0,
        };
        let memory_eligible = current
            .private_bytes
            .is_some_and(|bytes| bytes >= memory_threshold);
        if cpu_percent < f64::from(request.cpu_threshold_percent) && !memory_eligible {
            continue;
        }
        let signature = provider.verify_signature(current_path);
        candidates.push(HighResourceCandidate {
            process_id: current.process_id,
            name: current.name.clone(),
            start_time_ticks: current_start,
            image_path: current_path.to_owned(),
            parent_process_id: current.parent_process_id,
            cpu_percent: (cpu_percent * 100.0).round() / 100.0,
            private_bytes: current.private_bytes,
            candidate_eligible: signature.status.candidate_eligible(),
            signature,
        });
    }
    let status = if candidates.is_empty() {
        HighResourceScanStatus::Success
    } else {
        HighResourceScanStatus::Partial
    };
    let message = if candidates.is_empty() {
        "高资源进程检查完成，未发现达到阈值的进程。"
    } else {
        "已发现达到资源阈值的进程；签名异常候选需要进一步人工核验。"
    }
    .to_owned();
    Ok(HighResourceScanResult {
        status,
        candidates,
        sample_milliseconds: sampling_started.elapsed().as_millis(),
        message,
    })
}

fn validate_request(request: &HighResourceScanRequest) -> Result<(), AppError> {
    if !(1..=120).contains(&request.cpu_sample_seconds) {
        return Err(AppError::new("CPU 采样时间必须在 1 到 120 秒之间。"));
    }
    if !(1..=100).contains(&request.cpu_threshold_percent) {
        return Err(AppError::new("CPU 阈值必须在 1 到 100 之间。"));
    }
    if !(1..=100).contains(&request.private_memory_threshold_percent) {
        return Err(AppError::new("私有内存阈值必须在 1 到 100 之间。"));
    }
    Ok(())
}

fn wait_for_sample(
    request: &HighResourceScanRequest,
    cancellation: &CancellationToken,
    started: Instant,
) -> bool {
    let duration = Duration::from_secs(u64::from(request.cpu_sample_seconds));
    while started.elapsed() < duration {
        if cancellation.is_cancelled() || cancel_file_exists(request.cancel_file.as_deref()) {
            return true;
        }
        thread::sleep(Duration::from_millis(100).min(duration.saturating_sub(started.elapsed())));
    }
    cancellation.is_cancelled() || cancel_file_exists(request.cancel_file.as_deref())
}

fn cancel_file_exists(cancel_file: Option<&str>) -> bool {
    cancel_file
        .filter(|path| !path.trim().is_empty())
        .is_some_and(|path| Path::new(path).is_file())
}

fn cancelled_result(started: Instant) -> HighResourceScanResult {
    HighResourceScanResult {
        status: HighResourceScanStatus::Cancelled,
        candidates: Vec::new(),
        sample_milliseconds: started.elapsed().as_millis(),
        message: "高资源进程检查已取消，未执行处置。".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        group_high_resource_candidates, run_high_resource_process_check, same_directory_snapshot,
        HighResourceCandidate, HighResourceProcessProvider, HighResourceScanRequest,
        HighResourceScanStatus, ProcessDirectoryItemPreview, ProcessDirectoryPreview,
        ProcessSignature, ProcessSnapshot, SignatureStatus,
    };
    use crate::cancellation::CancellationToken;
    use crate::error::AppError;
    use std::sync::Mutex;

    struct FakeProvider {
        snapshots: Mutex<Vec<Vec<ProcessSnapshot>>>,
        signature: SignatureStatus,
    }

    impl HighResourceProcessProvider for FakeProvider {
        fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError> {
            Ok(self.snapshots.lock().unwrap().remove(0))
        }
        fn logical_processor_count(&self) -> Result<u32, AppError> {
            Ok(4)
        }
        fn physical_memory_bytes(&self) -> Result<u64, AppError> {
            Ok(1000)
        }
        fn verify_signature(&self, _image_path: &str) -> ProcessSignature {
            ProcessSignature {
                status: self.signature,
                message: self.signature.as_str().to_owned(),
                file_hash: Some("hash".to_owned()),
            }
        }
    }

    fn process(cpu: u64, memory: u64, start: u64, path: &str) -> ProcessSnapshot {
        ProcessSnapshot {
            process_id: 7,
            name: "sample".to_owned(),
            start_time_ticks: Some(start),
            image_path: Some(path.to_owned()),
            parent_process_id: Some(1),
            cpu_time_ticks: Some(cpu),
            private_bytes: Some(memory),
            working_set_bytes: Some(memory),
        }
    }

    #[test]
    fn groups_candidates_by_case_insensitive_parent_directory() {
        let candidate = |process_id, image_path: &str| HighResourceCandidate {
            process_id,
            name: format!("process-{process_id}.exe"),
            start_time_ticks: 10,
            image_path: image_path.to_owned(),
            parent_process_id: None,
            cpu_percent: 50.0,
            private_bytes: Some(1024),
            signature: ProcessSignature {
                status: SignatureStatus::NotSigned,
                message: "unsigned".to_owned(),
                file_hash: Some("hash".to_owned()),
            },
            candidate_eligible: true,
        };
        let groups = group_high_resource_candidates(&[
            candidate(1, r"C:\Apps\Risk\one.exe"),
            candidate(2, r"c:\apps\risk\two.exe"),
            candidate(3, r"C:\Other\three.exe"),
        ]);
        assert_eq!(groups.len(), 2);
        let shared = groups
            .iter()
            .find(|group| group.candidates.len() == 2)
            .expect("same parent directory is grouped");
        assert_eq!(shared.candidates[0].process_id, 1);
        assert_eq!(shared.candidates[1].process_id, 2);
        let roots = group_high_resource_candidates(&[candidate(4, r"C:\root.exe")]);
        assert!(roots.iter().any(|group| group.parent_directory == r"C:\"));
    }

    #[test]
    fn directory_snapshot_comparison_ignores_candidate_image_name() {
        let preview = ProcessDirectoryPreview {
            image_path: r"C:\Apps\Risk\one.exe".to_owned(),
            parent_directory: r"C:\Apps\Risk".to_owned(),
            items: vec![ProcessDirectoryItemPreview {
                relative_path: "one.exe".to_owned(),
                is_directory: false,
                is_reparse_point: false,
                length: 10,
                attributes: 0x20,
                last_write_time_ticks: Some(100),
            }],
            file_count: 1,
            directory_count: 0,
            total_bytes: 10,
            protected: false,
        };
        let second_candidate_preview = ProcessDirectoryPreview {
            image_path: r"C:\Apps\Risk\two.exe".to_owned(),
            ..preview.clone()
        };
        assert!(same_directory_snapshot(&preview, &second_candidate_preview));
    }

    fn provider(
        before: ProcessSnapshot,
        after: ProcessSnapshot,
        signature: SignatureStatus,
    ) -> FakeProvider {
        FakeProvider {
            snapshots: Mutex::new(vec![vec![before], vec![after]]),
            signature,
        }
    }

    #[test]
    fn flags_cpu_or_private_memory_thresholds_and_preserves_signature_eligibility() {
        let cpu = provider(
            process(0, 10, 1, r"C:\bad.exe"),
            process(20_000_000, 10, 1, r"c:\BAD.exe"),
            SignatureStatus::NotSigned,
        );
        let request = HighResourceScanRequest {
            cpu_sample_seconds: 1,
            cpu_threshold_percent: 40,
            private_memory_threshold_percent: 20,
            cancel_file: None,
        };
        let result =
            run_high_resource_process_check(&cpu, &request, &CancellationToken::default()).unwrap();
        assert_eq!(result.status, HighResourceScanStatus::Partial);
        assert_eq!(result.candidates.len(), 1);
        assert!(result.candidates[0].candidate_eligible);

        let memory = provider(
            process(0, 10, 1, r"C:\large.exe"),
            process(0, 200, 1, r"C:\large.exe"),
            SignatureStatus::Valid,
        );
        let result =
            run_high_resource_process_check(&memory, &request, &CancellationToken::default())
                .unwrap();
        assert_eq!(result.candidates.len(), 1);
        assert!(!result.candidates[0].candidate_eligible);
    }

    #[test]
    fn rejects_pid_reuse_and_image_path_changes_between_snapshots() {
        let reused = provider(
            process(0, 500, 1, r"C:\a.exe"),
            process(0, 500, 2, r"C:\a.exe"),
            SignatureStatus::NotSigned,
        );
        let request = HighResourceScanRequest {
            cpu_sample_seconds: 1,
            private_memory_threshold_percent: 1,
            ..HighResourceScanRequest::default()
        };
        let result =
            run_high_resource_process_check(&reused, &request, &CancellationToken::default())
                .unwrap();
        assert!(result.candidates.is_empty());

        let changed = provider(
            process(0, 500, 1, r"C:\a.exe"),
            process(0, 500, 1, r"C:\b.exe"),
            SignatureStatus::NotSigned,
        );
        let result =
            run_high_resource_process_check(&changed, &request, &CancellationToken::default())
                .unwrap();
        assert!(result.candidates.is_empty());
    }

    #[test]
    fn cancelled_scan_never_checks_signature_or_returns_partial_candidates() {
        let provider = provider(
            process(0, 1000, 1, r"C:\bad.exe"),
            process(20_000_000, 1000, 1, r"C:\bad.exe"),
            SignatureStatus::NotSigned,
        );
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let result = run_high_resource_process_check(
            &provider,
            &HighResourceScanRequest {
                cpu_sample_seconds: 1,
                ..HighResourceScanRequest::default()
            },
            &cancellation,
        )
        .unwrap();
        assert_eq!(result.status, HighResourceScanStatus::Cancelled);
        assert!(result.candidates.is_empty());
    }
}
