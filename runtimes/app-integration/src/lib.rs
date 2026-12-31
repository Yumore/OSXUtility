#[path = "features/android/android_adaptation.rs"]
mod android_adaptation;
#[path = "features/android/android_adaptation_explorer.rs"]
mod android_adaptation_explorer;
#[path = "features/android/android_adb.rs"]
mod android_adb;
#[path = "features/android/android_apk_manifest.rs"]
mod android_apk_manifest;
#[path = "features/android/android_app_update.rs"]
mod android_app_update;
#[path = "features/android/android_backup.rs"]
mod android_backup;
#[path = "features/android/android_cleanad_update.rs"]
mod android_cleanad_update;
#[path = "features/android/android_cleanup.rs"]
mod android_cleanup;
#[path = "features/android/android_device_session.rs"]
mod android_device_session;
#[path = "features/android/android_diagnostics.rs"]
mod android_diagnostics;
#[path = "features/android/android_finalize.rs"]
mod android_finalize;
#[path = "features/android/android_notification_channels.rs"]
mod android_notification_channels;
#[path = "features/android/android_page_identity.rs"]
mod android_page_identity;
#[cfg(windows)]
#[path = "features/android/android_platform_tools.rs"]
mod android_platform_tools;
#[path = "features/android/android_quickapps.rs"]
mod android_quickapps;
#[path = "features/android/android_recipe_catalog.rs"]
mod android_recipe_catalog;
#[path = "features/android/android_recipe_runner.rs"]
mod android_recipe_runner;
#[cfg(windows)]
#[path = "features/android/android_status.rs"]
mod android_status;
#[path = "features/android/android_ui_automation.rs"]
mod android_ui_automation;
#[path = "features/android/android_ui_hierarchy.rs"]
mod android_ui_hierarchy;
#[path = "features/android/android_window_identity.rs"]
mod android_window_identity;
#[cfg(windows)]
#[path = "features/security/clamav_runtime.rs"]
mod clamav_runtime;
#[cfg(windows)]
#[path = "features/security/clamav_scan.rs"]
mod clamav_scan;
#[path = "features/shared/command_spec.rs"]
mod command_spec;
#[cfg(windows)]
#[path = "features/cleanup/component_store_cleanup.rs"]
mod component_store_cleanup;
#[cfg(windows)]
#[path = "features/security/defender_management.rs"]
mod defender_management;
#[cfg(windows)]
#[path = "features/security/defender_scan.rs"]
mod defender_scan;
#[cfg(windows)]
#[path = "features/updates/definition_update.rs"]
mod definition_update;
#[cfg(windows)]
#[path = "features/security/kudu_malware_scan.rs"]
mod kudu_malware_scan;
#[path = "features/monitoring/kudu_performance_diagnostics_store.rs"]
mod kudu_performance_diagnostics_store;
#[path = "features/monitoring/kudu_performance_diagnostics_service.rs"]
mod kudu_performance_diagnostics_service;
#[cfg(windows)]
#[path = "features/cleanup/kudu_system_managed_cleanup.rs"]
mod kudu_system_managed_cleanup;
#[path = "features/monitoring/process_result.rs"]
mod process_result;
#[path = "features/monitoring/process_runner.rs"]
mod process_runner;
#[cfg(windows)]
#[path = "features/release/release_archive.rs"]
mod release_archive;
#[cfg(windows)]
#[path = "features/release/release_package.rs"]
mod release_package;
#[cfg(any(windows, test))]
#[path = "features/release/yara_license.rs"]
mod yara_license;
#[cfg(windows)]
#[path = "features/updates/software_update.rs"]
mod software_update;
#[cfg(windows)]
#[path = "features/cleanup/system_cleanup.rs"]
mod system_cleanup;
#[cfg(windows)]
#[path = "features/debloat/win11_debloat_app_removal.rs"]
mod win11_debloat_app_removal;
#[cfg(windows)]
#[path = "features/debloat/win11_debloat_optional_features.rs"]
mod win11_debloat_optional_features;
#[cfg(windows)]
#[path = "features/system/windows_activation.rs"]
mod windows_activation;
#[cfg(windows)]
#[path = "features/network/windows_http.rs"]
mod windows_http;
#[cfg(windows)]
#[path = "features/security/yara_maintenance.rs"]
mod yara_maintenance;
#[cfg(windows)]
#[path = "features/security/yara_scan.rs"]
mod yara_scan;

pub use android_adaptation::AndroidModelExplorer;
pub use android_adaptation_explorer::{
    AndroidAdaptationExplorationReport, AndroidAdaptationExplorationRow, AndroidAdaptationExplorer,
};
pub use android_adb::{
    validate_adb_path, validate_adb_path_with_cancellation, AndroidAdbCandidate,
    AndroidAdbCommandOutput, AndroidAdbProvider, AndroidAdbSource,
};
pub use android_app_update::AndroidAppVersionChecker;
pub use android_backup::{
    AndroidBackupProvider, AndroidBackupRequest, AndroidBackupSummary,
    AndroidLegacyBackupDiscovery,
};
pub use android_cleanad_update::{
    AndroidCleanAdPlan, AndroidCleanAdUpdateReceipt, AndroidCleanAdUpdateService,
    AndroidCleanAdUpdateSource,
};
pub use android_cleanup::AndroidCleanupScanner;
pub use android_device_session::AndroidDeviceSession;
pub use android_diagnostics::{classify_android_ui_scan_failure, AndroidDiagnosticsProvider};
pub use android_finalize::AndroidFinalizeProvider;
pub use android_notification_channels::AndroidNotificationChannelScanner;
pub use android_page_identity::AndroidPageIdentityProvider;
#[cfg(windows)]
pub use android_platform_tools::{AndroidPlatformToolsInstaller, AndroidPlatformToolsReleaseInfo};
pub use android_quickapps::AndroidQuickAppServiceProvider;
pub use android_recipe_catalog::AndroidRecipeCatalogProvider;
pub use android_recipe_runner::AndroidRecipeRunner;
#[cfg(windows)]
pub use android_status::AndroidStatusSnapshotProvider;
pub use android_ui_automation::{AndroidPoint, AndroidUiAutomation};
pub use android_ui_hierarchy::{
    AndroidScreenSize, AndroidUiBounds, AndroidUiHierarchy, AndroidUiHierarchyReader, AndroidUiNode,
};
pub use android_window_identity::AndroidWindowIdentityProvider;
#[cfg(windows)]
pub use clamav_scan::WindowsClamAvScanner;
pub use command_spec::CommandSpec;
#[cfg(windows)]
pub use component_store_cleanup::WindowsComponentStoreCleanup;
#[cfg(windows)]
pub use defender_management::WindowsDefenderManagement;
#[cfg(windows)]
pub use defender_scan::{inspect_defender_engine, DefenderEngineInfo, WindowsDefenderScanner};
#[cfg(windows)]
pub use definition_update::WindowsDefinitionUpdater;
#[cfg(windows)]
pub use kudu_malware_scan::WindowsKuduMalwareScanner;
pub use kudu_performance_diagnostics_store::{
    DiagnosticRecordingLease, DiagnosticSessionCipher, DiagnosticSessionStore,
};
pub use kudu_performance_diagnostics_service::{
    DiagnosticCloudMethod, DiagnosticCloudTransport, DiagnosticCloudTransportError,
    KuduCloudCredentials, KuduSettingsProvider, PerformanceDiagnosticsService,
};
pub(crate) use kudu_performance_diagnostics_store::DiagnosticPrivateUploadReference;
#[cfg(windows)]
pub use kudu_system_managed_cleanup::WindowsKuduSystemManagedCleanup;
pub use process_result::ProcessResult;
pub use process_runner::ProcessRunner;
#[cfg(windows)]
pub use release_archive::{create_release_archive, ReleaseArchiveSummary};
#[cfg(windows)]
pub use release_package::{ReleaseExecutables, ReleasePackageService, ReleaseStageSummary};
#[cfg(windows)]
pub use software_update::{find_winget_package_executable, WindowsSoftwareUpdateProvider};
#[cfg(windows)]
pub use system_cleanup::WindowsSystemCleanup;
#[cfg(windows)]
pub use win11_debloat_app_removal::{
    list_installed_win11_debloat_winget_ids, remove_selected_win11_debloat_winget_apps,
};
#[cfg(windows)]
pub use win11_debloat_optional_features::{
    run_win11_debloat_optional_feature, Win11DebloatOptionalFeatureResult,
    Win11DebloatOptionalFeatureStepResult, WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
    WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION,
};
#[cfg(windows)]
pub use windows_activation::WindowsActivationService;
#[cfg(windows)]
pub use yara_maintenance::WindowsYaraMaintainer;
#[cfg(windows)]
pub use yara_scan::{run_yara_worker, WindowsYaraScanner};
