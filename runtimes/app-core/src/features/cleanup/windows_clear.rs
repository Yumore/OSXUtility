use crate::error::AppError;
use crate::operation_id::OperationId;
use crate::pause_token::PauseToken;
use std::collections::{BTreeMap, BTreeSet};

use crate::cancellation::CancellationToken;

pub const WINDOWS_CLEAR_MIGRATE_CONFIRMATION: &str = "MIGRATE-WINDOWSCLEAR";
pub const WINDOWS_CLEAR_RESTORE_CONFIRMATION: &str = "RESTORE-WINDOWSCLEAR";
pub const WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION: &str = "RESTORE-WINDOWSCLEAR-BATCH";
pub const WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION: &str = "REMOVE-WINDOWSCLEAR-HISTORY";
pub const WINDOWS_CLEAR_STOP_PROCESSES_CONFIRMATION: &str = "STOP-WINDOWSCLEAR-PROCESSES";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearScanSource {
    pub enabled: bool,
    pub label: String,
    pub path: String,
    pub target_subdir: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearDirectoryMeasurement {
    pub name: String,
    pub path: String,
    pub parent_path: String,
    pub label: String,
    pub target_subdir: String,
    pub byte_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub struct WindowsClearMeasurementBatch {
    pub measurements: Vec<WindowsClearDirectoryMeasurement>,
    pub incomplete_parent_paths: Vec<String>,
    pub scan_errors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearCandidate {
    pub name: String,
    pub path: String,
    pub parent_path: String,
    pub label: String,
    pub target_subdir: String,
    pub byte_count: u64,
    pub parent_byte_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearScan {
    pub candidates: Vec<WindowsClearCandidate>,
    pub scanned_directory_count: usize,
    pub incomplete_parent_paths: Vec<String>,
    pub scan_errors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearMigrationRecord {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub target_path: String,
    pub size_bytes: u64,
    pub timestamp: u64,
    pub batch_id: Option<String>,
    pub batch_timestamp: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsClearMigrationOutcome {
    pub record: Option<WindowsClearMigrationRecord>,
    pub succeeded: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WindowsClearRestoreBatchResult {
    pub outcomes: Vec<WindowsClearMigrationOutcome>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WindowsClearMigrationProgress {
    pub completed: usize,
    pub total: usize,
    pub current_name: Option<String>,
    pub copied_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WindowsClearCopySettings {
    pub parallel_copy: bool,
    pub parallelism: usize,
}

pub struct WindowsClearMigrationExecution<'a> {
    pub batch_id: &'a str,
    pub batch_timestamp: u64,
    pub pause: &'a PauseToken,
    pub copy_settings: WindowsClearCopySettings,
    pub allow_existing_target_merge: bool,
    pub on_bytes_copied: &'a (dyn Fn(u64) + Send + Sync),
}

impl Default for WindowsClearCopySettings {
    fn default() -> Self {
        Self {
            parallel_copy: true,
            parallelism: 6,
        }
    }
}

impl WindowsClearCopySettings {
    pub fn worker_count(self) -> usize {
        if self.parallel_copy {
            self.parallelism.clamp(2, 16)
        } else {
            1
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WindowsClearMigrationBatchResult {
    pub outcomes: Vec<WindowsClearMigrationOutcome>,
    pub cancelled: bool,
}

pub struct WindowsClearMigrationRequest<'a> {
    pub candidates: &'a [WindowsClearCandidate],
    pub target_root: &'a str,
    pub confirmed: bool,
    pub phrase: &'a str,
    pub allow_existing_target_merge: bool,
    pub cancellation: &'a CancellationToken,
    pub pause: &'a PauseToken,
    pub copy_settings: WindowsClearCopySettings,
}

pub trait WindowsClearScanner: Send + Sync {
    fn measure(
        &self,
        sources: &[WindowsClearScanSource],
    ) -> Result<WindowsClearMeasurementBatch, AppError>;
}

pub trait WindowsClearMigrationExecutor: Send + Sync {
    fn history(&self) -> Result<Vec<WindowsClearMigrationRecord>, AppError>;
    fn remove_history_record(&self, record_id: &str) -> Result<(), AppError>;
    fn migrate(
        &self,
        candidate: &WindowsClearCandidate,
        target_root: &str,
        execution: WindowsClearMigrationExecution<'_>,
    ) -> Result<WindowsClearMigrationRecord, AppError>;
    fn restore(
        &self,
        record_id: &str,
        copy_settings: WindowsClearCopySettings,
    ) -> Result<WindowsClearMigrationRecord, AppError>;
}

pub fn remove_windows_clear_history_record(
    executor: &dyn WindowsClearMigrationExecutor,
    record_id: &str,
    confirmed: bool,
    phrase: &str,
) -> Result<(), AppError> {
    if record_id.trim().is_empty()
        || !confirmed
        || phrase != WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION
    {
        return Err(AppError::new(
            "移除 WindowsClear 历史记录需要勾选确认并输入准确短语。",
        ));
    }
    executor.remove_history_record(record_id)
}

pub trait WindowsClearSettingsProvider: Send + Sync {
    fn save(
        &self,
        target_root: &str,
        scan_sources: &[WindowsClearScanSource],
        copy_settings: WindowsClearCopySettings,
    ) -> Result<(), AppError>;
}

pub fn windows_clear_migration_authorized(
    candidates: &[WindowsClearCandidate],
    target_root: &str,
    confirmed: bool,
    phrase: &str,
) -> bool {
    !candidates.is_empty()
        && !target_root.trim().is_empty()
        && confirmed
        && phrase == WINDOWS_CLEAR_MIGRATE_CONFIRMATION
}

pub fn windows_clear_resource_is_within_source(resource_path: &str, source_path: &str) -> bool {
    let resource = normalize_windows_clear_resource_path(resource_path);
    let source = normalize_windows_clear_resource_path(source_path);
    !source.is_empty()
        && (resource == source
            || resource
                .strip_prefix(&source)
                .is_some_and(|suffix| suffix.starts_with('\\')))
}

fn normalize_windows_clear_resource_path(path: &str) -> String {
    let mut normalized = path.trim().replace('/', "\\").to_lowercase();
    for prefix in ["\\\\?\\", "\\??\\"] {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            normalized = rest.to_owned();
            break;
        }
    }
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    normalized
}

pub fn run_windows_clear_migrations(
    executor: &dyn WindowsClearMigrationExecutor,
    candidates: &[WindowsClearCandidate],
    target_root: &str,
    confirmed: bool,
    phrase: &str,
) -> Result<Vec<WindowsClearMigrationOutcome>, AppError> {
    run_windows_clear_migrations_cancellable(
        executor,
        WindowsClearMigrationRequest {
            candidates,
            target_root,
            confirmed,
            phrase,
            allow_existing_target_merge: false,
            cancellation: &CancellationToken::default(),
            pause: &PauseToken::default(),
            copy_settings: WindowsClearCopySettings::default(),
        },
        |_| {},
    )
    .map(|result| result.outcomes)
}

pub fn run_windows_clear_migrations_cancellable(
    executor: &dyn WindowsClearMigrationExecutor,
    request: WindowsClearMigrationRequest<'_>,
    on_progress: impl Fn(WindowsClearMigrationProgress) + Send + Sync,
) -> Result<WindowsClearMigrationBatchResult, AppError> {
    let WindowsClearMigrationRequest {
        candidates,
        target_root,
        confirmed,
        phrase,
        allow_existing_target_merge,
        cancellation,
        pause,
        copy_settings,
    } = request;
    if !windows_clear_migration_authorized(candidates, target_root, confirmed, phrase) {
        return Err(AppError::new(
            "WindowsClear 迁移需要至少一个候选、目标路径、显式确认和精确确认短语。",
        ));
    }
    let batch_id = OperationId::new().to_string();
    let batch_timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let total = candidates.len();
    let total_bytes = candidates.iter().fold(0u64, |total, candidate| {
        total.saturating_add(candidate.byte_count)
    });
    let mut copied_bytes = 0u64;
    let mut result = WindowsClearMigrationBatchResult::default();
    for (index, candidate) in candidates.iter().enumerate() {
        if cancellation.is_cancelled() {
            result.cancelled = true;
            break;
        }
        on_progress(WindowsClearMigrationProgress {
            completed: index,
            total,
            current_name: Some(candidate.name.clone()),
            copied_bytes,
            total_bytes,
        });
        let current_copied_bytes = std::sync::atomic::AtomicU64::new(0);
        let report_bytes = |byte_count: u64| {
            let current = current_copied_bytes
                .fetch_add(byte_count, std::sync::atomic::Ordering::Relaxed)
                .saturating_add(byte_count);
            on_progress(WindowsClearMigrationProgress {
                completed: index,
                total,
                current_name: Some(candidate.name.clone()),
                copied_bytes: copied_bytes.saturating_add(current),
                total_bytes,
            });
        };
        result.outcomes.push(
            match executor.migrate(
                candidate,
                target_root,
                WindowsClearMigrationExecution {
                    batch_id: &batch_id,
                    batch_timestamp,
                    pause,
                    copy_settings,
                    allow_existing_target_merge,
                    on_bytes_copied: &report_bytes,
                },
            ) {
                Ok(record) => WindowsClearMigrationOutcome {
                    record: Some(record),
                    succeeded: true,
                    message: "目录已迁移并创建 Junction。".to_owned(),
                },
                Err(error) => WindowsClearMigrationOutcome {
                    record: None,
                    succeeded: false,
                    message: error.to_string(),
                },
            },
        );
        if result
            .outcomes
            .last()
            .is_some_and(|outcome| outcome.succeeded)
        {
            copied_bytes = copied_bytes.saturating_add(candidate.byte_count);
        }
        on_progress(WindowsClearMigrationProgress {
            completed: index + 1,
            total,
            current_name: None,
            copied_bytes,
            total_bytes,
        });
    }
    result.cancelled |= cancellation.is_cancelled() && result.outcomes.len() < total;
    Ok(result)
}

pub fn run_windows_clear_restore(
    executor: &dyn WindowsClearMigrationExecutor,
    record_id: &str,
    copy_settings: WindowsClearCopySettings,
    confirmed: bool,
    phrase: &str,
) -> Result<WindowsClearMigrationRecord, AppError> {
    if record_id.trim().is_empty() || !confirmed || phrase != WINDOWS_CLEAR_RESTORE_CONFIRMATION {
        return Err(AppError::new(
            "WindowsClear 还原需要选择历史记录、显式确认和精确确认短语。",
        ));
    }
    executor.restore(record_id, copy_settings)
}

pub fn run_windows_clear_restore_batch(
    executor: &dyn WindowsClearMigrationExecutor,
    record_id: &str,
    copy_settings: WindowsClearCopySettings,
    confirmed: bool,
    phrase: &str,
) -> Result<WindowsClearRestoreBatchResult, AppError> {
    if record_id.trim().is_empty()
        || !confirmed
        || phrase != WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION
    {
        return Err(AppError::new(
            "WindowsClear 批次还原需要选择记录、显式确认和精确确认短语。",
        ));
    }
    let history = executor.history()?;
    let anchor = history
        .iter()
        .find(|record| record.id == record_id)
        .ok_or_else(|| AppError::new("WindowsClear 批次还原记录不存在或已变化。"))?;
    let batch_key = windows_clear_batch_key(anchor).to_owned();
    let records = history
        .into_iter()
        .filter(|record| windows_clear_batch_key(record) == batch_key)
        .collect::<Vec<_>>();
    let mut result = WindowsClearRestoreBatchResult::default();
    for record in records {
        match executor.restore(&record.id, copy_settings) {
            Ok(restored) => result.outcomes.push(WindowsClearMigrationOutcome {
                message: format!("{} 已还原。", restored.name),
                record: Some(restored),
                succeeded: true,
            }),
            Err(error) => {
                result.outcomes.push(WindowsClearMigrationOutcome {
                    message: error.to_string(),
                    record: Some(record),
                    succeeded: false,
                });
                break;
            }
        }
    }
    Ok(result)
}

fn windows_clear_batch_key(record: &WindowsClearMigrationRecord) -> &str {
    record
        .batch_id
        .as_deref()
        .filter(|batch_id| !batch_id.trim().is_empty())
        .unwrap_or(&record.id)
}

pub fn scan_windows_clear_folders(
    scanner: &dyn WindowsClearScanner,
    sources: &[WindowsClearScanSource],
) -> Result<WindowsClearScan, AppError> {
    let batch = scanner.measure(sources)?;
    let incomplete = batch
        .incomplete_parent_paths
        .iter()
        .map(|path| normalize_windows_clear_path(path))
        .collect::<BTreeSet<_>>();
    let scanned_directory_count = batch.measurements.len();
    let mut totals = BTreeMap::<String, u64>::new();
    for measurement in &batch.measurements {
        let parent = normalize_windows_clear_path(&measurement.parent_path);
        if !incomplete.contains(&parent) {
            let total = totals.entry(parent).or_default();
            *total = total.saturating_add(measurement.byte_count);
        }
    }

    let mut candidates = batch
        .measurements
        .into_iter()
        .filter_map(|measurement| {
            let normalized_parent = normalize_windows_clear_path(&measurement.parent_path);
            if incomplete.contains(&normalized_parent) {
                return None;
            }
            let parent_byte_count = *totals.get(&normalized_parent)?;
            if parent_byte_count == 0
                || u128::from(measurement.byte_count).saturating_mul(10)
                    <= u128::from(parent_byte_count)
            {
                return None;
            }
            Some(WindowsClearCandidate {
                name: measurement.name,
                path: measurement.path,
                parent_path: measurement.parent_path,
                label: measurement.label,
                target_subdir: measurement.target_subdir,
                byte_count: measurement.byte_count,
                parent_byte_count,
            })
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        right
            .byte_count
            .cmp(&left.byte_count)
            .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
    });
    Ok(WindowsClearScan {
        candidates,
        scanned_directory_count,
        incomplete_parent_paths: batch.incomplete_parent_paths,
        scan_errors: batch.scan_errors,
    })
}

fn normalize_windows_clear_path(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{
        remove_windows_clear_history_record, run_windows_clear_migrations,
        run_windows_clear_restore_batch, scan_windows_clear_folders,
        windows_clear_migration_authorized, windows_clear_resource_is_within_source, PauseToken,
        WindowsClearCandidate, WindowsClearCopySettings, WindowsClearDirectoryMeasurement,
        WindowsClearMeasurementBatch, WindowsClearMigrationExecution,
        WindowsClearMigrationExecutor, WindowsClearMigrationRecord, WindowsClearScanSource,
        WindowsClearScanner, WINDOWS_CLEAR_MIGRATE_CONFIRMATION,
        WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION, WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION,
    };
    use crate::cancellation::CancellationToken;
    use crate::error::AppError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeScanner(WindowsClearMeasurementBatch);

    impl WindowsClearScanner for FakeScanner {
        fn measure(
            &self,
            _sources: &[WindowsClearScanSource],
        ) -> Result<WindowsClearMeasurementBatch, AppError> {
            Ok(self.0.clone())
        }
    }

    struct FakeMigrationExecutor(AtomicUsize);

    impl WindowsClearMigrationExecutor for FakeMigrationExecutor {
        fn history(&self) -> Result<Vec<WindowsClearMigrationRecord>, AppError> {
            Ok(Vec::new())
        }

        fn remove_history_record(&self, record_id: &str) -> Result<(), AppError> {
            Err(AppError::new(format!(
                "unexpected history removal: {record_id}"
            )))
        }

        fn migrate(
            &self,
            candidate: &WindowsClearCandidate,
            _target_root: &str,
            execution: WindowsClearMigrationExecution<'_>,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            (execution.on_bytes_copied)(candidate.byte_count);
            Ok(WindowsClearMigrationRecord {
                id: "record".to_owned(),
                name: candidate.name.clone(),
                source_path: candidate.path.clone(),
                target_path: "D:\\WindowsClear\\AppData\\fixture".to_owned(),
                size_bytes: candidate.byte_count,
                timestamp: execution.batch_timestamp,
                batch_id: Some(execution.batch_id.to_owned()),
                batch_timestamp: Some(execution.batch_timestamp),
            })
        }

        fn restore(
            &self,
            record_id: &str,
            _copy_settings: WindowsClearCopySettings,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            Err(AppError::new(format!("unexpected restore: {record_id}")))
        }
    }

    struct FakeBatchRestoreExecutor {
        records: Vec<WindowsClearMigrationRecord>,
        restored: std::sync::Mutex<Vec<String>>,
        fail_id: Option<String>,
    }

    impl WindowsClearMigrationExecutor for FakeBatchRestoreExecutor {
        fn history(&self) -> Result<Vec<WindowsClearMigrationRecord>, AppError> {
            Ok(self.records.clone())
        }

        fn remove_history_record(&self, _record_id: &str) -> Result<(), AppError> {
            Ok(())
        }

        fn migrate(
            &self,
            _candidate: &WindowsClearCandidate,
            _target_root: &str,
            _execution: WindowsClearMigrationExecution<'_>,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            Err(AppError::new("unexpected migration"))
        }

        fn restore(
            &self,
            record_id: &str,
            _copy_settings: WindowsClearCopySettings,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            self.restored.lock().unwrap().push(record_id.to_owned());
            if self.fail_id.as_deref() == Some(record_id) {
                return Err(AppError::new("fixture restore failure"));
            }
            self.records
                .iter()
                .find(|record| record.id == record_id)
                .cloned()
                .ok_or_else(|| AppError::new("record missing"))
        }
    }

    struct CancellingMigrationExecutor {
        calls: AtomicUsize,
        cancellation: CancellationToken,
    }

    impl WindowsClearMigrationExecutor for CancellingMigrationExecutor {
        fn history(&self) -> Result<Vec<WindowsClearMigrationRecord>, AppError> {
            Ok(Vec::new())
        }

        fn remove_history_record(&self, record_id: &str) -> Result<(), AppError> {
            Err(AppError::new(format!(
                "unexpected history removal: {record_id}"
            )))
        }

        fn migrate(
            &self,
            candidate: &WindowsClearCandidate,
            _target_root: &str,
            execution: WindowsClearMigrationExecution<'_>,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            (execution.on_bytes_copied)(candidate.byte_count);
            self.cancellation.cancel();
            Ok(WindowsClearMigrationRecord {
                id: "record".to_owned(),
                name: candidate.name.clone(),
                source_path: candidate.path.clone(),
                target_path: "D:\\WindowsClear\\AppData\\fixture".to_owned(),
                size_bytes: candidate.byte_count,
                timestamp: execution.batch_timestamp,
                batch_id: Some(execution.batch_id.to_owned()),
                batch_timestamp: Some(execution.batch_timestamp),
            })
        }

        fn restore(
            &self,
            record_id: &str,
            _copy_settings: WindowsClearCopySettings,
        ) -> Result<WindowsClearMigrationRecord, AppError> {
            Err(AppError::new(format!("unexpected restore: {record_id}")))
        }
    }

    fn sample_candidate() -> WindowsClearCandidate {
        WindowsClearCandidate {
            name: "fixture".to_owned(),
            path: "C:\\Users\\u\\AppData\\Local\\fixture".to_owned(),
            parent_path: "C:\\Users\\u\\AppData\\Local".to_owned(),
            label: "LocalAppData".to_owned(),
            target_subdir: "Local".to_owned(),
            byte_count: 128,
            parent_byte_count: 256,
        }
    }

    fn sample_record(id: &str, batch_id: Option<&str>) -> WindowsClearMigrationRecord {
        WindowsClearMigrationRecord {
            id: id.to_owned(),
            name: id.to_owned(),
            source_path: format!("C:\\source\\{id}"),
            target_path: format!("D:\\target\\{id}"),
            size_bytes: 16,
            timestamp: 100,
            batch_id: batch_id.map(str::to_owned),
            batch_timestamp: Some(100),
        }
    }

    #[test]
    fn migration_requires_exact_confirmation_and_never_calls_executor_when_denied() {
        let candidate = sample_candidate();
        assert!(!windows_clear_migration_authorized(
            std::slice::from_ref(&candidate),
            "D:\\WindowsClear",
            true,
            "migrate-windowsclear"
        ));
        assert!(!windows_clear_migration_authorized(
            std::slice::from_ref(&candidate),
            "D:\\WindowsClear",
            false,
            WINDOWS_CLEAR_MIGRATE_CONFIRMATION
        ));
        let executor = FakeMigrationExecutor(AtomicUsize::new(0));
        assert!(run_windows_clear_migrations(
            &executor,
            &[candidate],
            "D:\\WindowsClear",
            true,
            "migrate-windowsclear"
        )
        .is_err());
        assert_eq!(executor.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn migration_runs_only_after_explicit_exact_confirmation() {
        let executor = FakeMigrationExecutor(AtomicUsize::new(0));
        let outcomes = run_windows_clear_migrations(
            &executor,
            &[sample_candidate()],
            "D:\\WindowsClear",
            true,
            WINDOWS_CLEAR_MIGRATE_CONFIRMATION,
        )
        .unwrap();
        assert_eq!(executor.0.load(Ordering::SeqCst), 1);
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].succeeded);
        assert!(outcomes[0].record.is_some());
    }

    #[test]
    fn migration_cancellation_finishes_current_directory_and_skips_the_next() {
        let cancellation = CancellationToken::default();
        let executor = CancellingMigrationExecutor {
            calls: AtomicUsize::new(0),
            cancellation: cancellation.clone(),
        };
        let progress = std::sync::Mutex::new(Vec::new());
        let result = super::run_windows_clear_migrations_cancellable(
            &executor,
            super::WindowsClearMigrationRequest {
                candidates: &[sample_candidate(), sample_candidate()],
                target_root: "D:\\WindowsClear",
                confirmed: true,
                phrase: WINDOWS_CLEAR_MIGRATE_CONFIRMATION,
                allow_existing_target_merge: false,
                cancellation: &cancellation,
                pause: &PauseToken::default(),
                copy_settings: WindowsClearCopySettings::default(),
            },
            |update| progress.lock().unwrap().push(update),
        )
        .unwrap();

        assert!(result.cancelled);
        assert_eq!(result.outcomes.len(), 1);
        assert_eq!(executor.calls.load(Ordering::SeqCst), 1);
        let progress = progress.into_inner().unwrap();
        assert_eq!(progress.len(), 3);
        assert_eq!(progress[0].current_name.as_deref(), Some("fixture"));
        assert_eq!(progress[1].copied_bytes, 128);
        assert_eq!(progress[2].completed, 1);
        assert_eq!(progress[2].copied_bytes, 128);
        assert_eq!(progress[2].total_bytes, 256);
    }

    fn measurement(path: &str, parent: &str, bytes: u64) -> WindowsClearDirectoryMeasurement {
        WindowsClearDirectoryMeasurement {
            name: path.rsplit(['\\', '/']).next().unwrap().to_owned(),
            path: path.to_owned(),
            parent_path: parent.to_owned(),
            label: "LocalAppData".to_owned(),
            target_subdir: "Local".to_owned(),
            byte_count: bytes,
        }
    }

    #[test]
    fn selects_only_directories_larger_than_ten_percent_of_complete_parent() {
        let scanner = FakeScanner(WindowsClearMeasurementBatch {
            measurements: vec![
                measurement(
                    "C:\\Users\\u\\AppData\\Local\\large",
                    "C:\\Users\\u\\AppData\\Local",
                    91,
                ),
                measurement(
                    "C:\\Users\\u\\AppData\\Local\\small",
                    "C:\\Users\\u\\AppData\\Local",
                    9,
                ),
                measurement(
                    "C:\\Users\\u\\AppData\\Local\\equal",
                    "C:\\Users\\u\\AppData\\Local",
                    10,
                ),
            ],
            ..Default::default()
        });
        let result = scan_windows_clear_folders(&scanner, &[]).unwrap();
        assert_eq!(result.candidates.len(), 1);
        assert_eq!(result.candidates[0].name, "large");
        assert_eq!(result.candidates[0].parent_byte_count, 110);
    }

    #[test]
    fn excludes_candidates_from_incomplete_parent_scans() {
        let scanner = FakeScanner(WindowsClearMeasurementBatch {
            measurements: vec![measurement("C:\\AppData\\large", "C:\\AppData", 100)],
            incomplete_parent_paths: vec!["c:\\appdata\\".to_owned()],
            scan_errors: vec!["Access denied".to_owned()],
        });
        let result = scan_windows_clear_folders(&scanner, &[]).unwrap();
        assert!(result.candidates.is_empty());
        assert_eq!(result.scan_errors, ["Access denied"]);
    }

    #[test]
    fn open_resource_match_must_be_inside_source_directory_boundary() {
        let source = r"C:\Users\u\AppData\Local\Widget";
        assert!(windows_clear_resource_is_within_source(
            r"c:/users/u/appdata/local/widget/cache.db",
            source
        ));
        assert!(windows_clear_resource_is_within_source(
            r"\\?\C:\Users\u\AppData\Local\Widget\cache.db",
            source
        ));
        assert!(windows_clear_resource_is_within_source(source, source));
        assert!(!windows_clear_resource_is_within_source(
            r"C:\Users\u\AppData\Local\Widget2\cache.db",
            source
        ));
        assert!(!windows_clear_resource_is_within_source(
            r"C:\Users\u\AppData\Local\Other\Widget\cache.db",
            source
        ));
    }

    #[test]
    fn history_removal_requires_exact_confirmation_and_a_record_id() {
        let executor = FakeMigrationExecutor(AtomicUsize::new(0));
        assert!(remove_windows_clear_history_record(&executor, "record", false, "").is_err());
        assert!(remove_windows_clear_history_record(
            &executor,
            "record",
            true,
            "remove-windowsclear-history"
        )
        .is_err());
        assert!(remove_windows_clear_history_record(
            &executor,
            " ",
            true,
            WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION
        )
        .is_err());
    }

    #[test]
    fn batch_restore_requires_exact_confirmation_before_reading_or_restoring() {
        let executor = FakeMigrationExecutor(AtomicUsize::new(0));
        let copy_settings = WindowsClearCopySettings::default();
        assert!(
            run_windows_clear_restore_batch(&executor, "record", copy_settings, false, "").is_err()
        );
        assert!(run_windows_clear_restore_batch(
            &executor,
            "record",
            copy_settings,
            true,
            "RESTORE-WINDOWSCLEAR"
        )
        .is_err());
        assert_eq!(executor.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn batch_restore_groups_legacy_records_and_stops_after_first_failure() {
        let executor = FakeBatchRestoreExecutor {
            records: vec![
                sample_record("first", Some("batch-a")),
                sample_record("failed", Some("batch-a")),
                sample_record("unrelated", Some("batch-b")),
            ],
            restored: std::sync::Mutex::new(Vec::new()),
            fail_id: Some("failed".to_owned()),
        };
        let result = run_windows_clear_restore_batch(
            &executor,
            "first",
            WindowsClearCopySettings::default(),
            true,
            WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION,
        )
        .unwrap();
        assert_eq!(result.outcomes.len(), 2);
        assert!(result.outcomes[0].succeeded);
        assert!(!result.outcomes[1].succeeded);
        assert_eq!(
            *executor.restored.lock().unwrap(),
            ["first".to_owned(), "failed".to_owned()]
        );
    }

    #[test]
    fn copy_worker_count_preserves_legacy_default_and_bounds_user_values() {
        assert_eq!(WindowsClearCopySettings::default().worker_count(), 6);
        assert_eq!(
            WindowsClearCopySettings {
                parallel_copy: false,
                parallelism: 12,
            }
            .worker_count(),
            1
        );
        assert_eq!(
            WindowsClearCopySettings {
                parallel_copy: true,
                parallelism: 0,
            }
            .worker_count(),
            2
        );
        assert_eq!(
            WindowsClearCopySettings {
                parallel_copy: true,
                parallelism: 100,
            }
            .worker_count(),
            16
        );
    }
}
