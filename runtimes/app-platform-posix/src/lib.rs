#[cfg(unix)]
#[path = "features/security/posix_malware_actions.rs"]
mod posix_malware_actions;

#[cfg(unix)]
#[path = "features/security/posix_malware_manifest.rs"]
mod posix_malware_manifest;

#[cfg(unix)]
#[path = "features/shared/kudu_config.rs"]
mod kudu_config;

#[cfg(unix)]
#[path = "features/shared/secret_store.rs"]
mod secret_store;

#[cfg(unix)]
#[path = "features/automation/kudu_schedule.rs"]
mod kudu_schedule;

#[cfg(unix)]
#[path = "features/cleanup/kudu_system_cleaner.rs"]
mod kudu_system_cleaner;

#[cfg(unix)]
#[path = "features/cleanup/kudu_privacy_traces.rs"]
mod kudu_privacy_traces;

#[cfg(unix)]
#[path = "features/monitoring/kudu_scan_history.rs"]
mod kudu_scan_history;

#[cfg(unix)]
#[path = "features/storage/posix_volume.rs"]
mod posix_volume;

#[cfg(unix)]
#[path = "features/storage/posix_storage_history.rs"]
mod posix_storage_history;

#[cfg(unix)]
pub use posix_malware_actions::PosixMalwareActionProvider;

#[cfg(unix)]
pub use kudu_config::{kudu_user_data_directory, PosixKuduSettingsStore};

#[cfg(unix)]
pub use secret_store::{PosixSecretStore, PosixSecretStoreError};

#[cfg(unix)]
pub use kudu_schedule::{
    PosixKuduScheduleClock, PosixKuduScheduleEnvironment, PosixKuduScheduleRuntimeProvider,
    PosixKuduScheduleStore,
};

#[cfg(unix)]
pub use kudu_scan_history::PosixKuduScanHistory;

#[cfg(unix)]
pub use posix_storage_history::PosixKuduStorageHistory;

#[cfg(unix)]
pub use kudu_system_cleaner::PosixKuduSystemCleaner;

#[cfg(unix)]
pub use kudu_privacy_traces::{
    PosixKuduPrivacyTraces, PosixPrivacyTraceCandidate, PosixPrivacyTraceCleanResult,
    PosixPrivacyTraceKind, PosixPrivacyTraceScan,
};
