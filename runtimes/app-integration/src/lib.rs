#[path = "features/android/android_adaptation.rs"]
mod android_adaptation;
#[path = "features/android/android_adb.rs"]
mod android_adb;
#[path = "features/android/android_app_update.rs"]
mod android_app_update;
#[path = "features/android/android_backup.rs"]
mod android_backup;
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
#[path = "features/android/android_platform_tools.rs"]
mod android_platform_tools;
#[path = "features/android/android_quickapps.rs"]
mod android_quickapps;
#[path = "features/android/android_recipe_catalog.rs"]
mod android_recipe_catalog;
#[path = "features/android/android_recipe_runner.rs"]
mod android_recipe_runner;
#[path = "features/android/android_status.rs"]
mod android_status;
#[path = "features/android/android_ui_automation.rs"]
mod android_ui_automation;
#[path = "features/android/android_ui_hierarchy.rs"]
mod android_ui_hierarchy;
#[path = "features/android/android_window_identity.rs"]
mod android_window_identity;
#[path = "features/security/clamav_runtime.rs"]
mod clamav_runtime;
#[path = "features/security/clamav_scan.rs"]
mod clamav_scan;
#[path = "features/shared/command_spec.rs"]
mod command_spec;
#[path = "features/cleanup/component_store_cleanup.rs"]
mod component_store_cleanup;
#[path = "features/security/defender_management.rs"]
mod defender_management;
#[path = "features/security/defender_scan.rs"]
mod defender_scan;
#[path = "features/updates/definition_update.rs"]
mod definition_update;
#[cfg(windows)]
#[path = "features/security/kudu_malware_scan.rs"]
mod kudu_malware_scan;
#[path = "features/cleanup/kudu_system_managed_cleanup.rs"]
mod kudu_system_managed_cleanup;
#[path = "features/monitoring/process_result.rs"]
mod process_result;
#[path = "features/monitoring/process_runner.rs"]
mod process_runner;
#[path = "features/release/release_archive.rs"]
mod release_archive;
#[path = "features/release/release_package.rs"]
mod release_package;
#[path = "features/updates/software_update.rs"]
mod software_update;
#[path = "features/cleanup/system_cleanup.rs"]
mod system_cleanup;
#[path = "features/debloat/win11_debloat_app_removal.rs"]
mod win11_debloat_app_removal;
#[path = "features/debloat/win11_debloat_optional_features.rs"]
mod win11_debloat_optional_features;
#[path = "features/system/windows_activation.rs"]
mod windows_activation;
#[path = "features/network/windows_http.rs"]
mod windows_http;
#[path = "features/security/yara_maintenance.rs"]
mod yara_maintenance;
#[path = "features/security/yara_scan.rs"]
mod yara_scan;

pub use android_adaptation::AndroidModelExplorer;
pub use android_adb::{
    validate_adb_path, AndroidAdbCandidate, AndroidAdbCommandOutput, AndroidAdbProvider,
    AndroidAdbSource,
};
pub use android_app_update::AndroidAppVersionChecker;
pub use android_backup::{
    AndroidBackupProvider, AndroidBackupRequest, AndroidLegacyBackupDiscovery,
};
pub use android_cleanup::AndroidCleanupScanner;
pub use android_device_session::AndroidDeviceSession;
pub use android_diagnostics::AndroidDiagnosticsProvider;
pub use android_finalize::AndroidFinalizeProvider;
pub use android_notification_channels::AndroidNotificationChannelScanner;
pub use android_page_identity::AndroidPageIdentityProvider;
pub use android_platform_tools::{AndroidPlatformToolsInstaller, AndroidPlatformToolsReleaseInfo};
pub use android_quickapps::AndroidQuickAppServiceProvider;
pub use android_recipe_catalog::AndroidRecipeCatalogProvider;
pub use android_recipe_runner::AndroidRecipeRunner;
pub use android_status::AndroidStatusSnapshotProvider;
pub use android_ui_automation::{AndroidPoint, AndroidUiAutomation};
pub use android_ui_hierarchy::{
    AndroidScreenSize, AndroidUiBounds, AndroidUiHierarchy, AndroidUiHierarchyReader, AndroidUiNode,
};
pub use android_window_identity::AndroidWindowIdentityProvider;
pub use clamav_scan::WindowsClamAvScanner;
pub use command_spec::CommandSpec;
pub use component_store_cleanup::WindowsComponentStoreCleanup;
pub use defender_management::WindowsDefenderManagement;
pub use defender_scan::{inspect_defender_engine, DefenderEngineInfo, WindowsDefenderScanner};
pub use definition_update::WindowsDefinitionUpdater;
#[cfg(windows)]
pub use kudu_malware_scan::WindowsKuduMalwareScanner;
pub use kudu_system_managed_cleanup::WindowsKuduSystemManagedCleanup;
pub use process_result::ProcessResult;
pub use process_runner::ProcessRunner;
pub use release_archive::{create_release_archive, ReleaseArchiveSummary};
pub use release_package::{ReleaseExecutables, ReleasePackageService, ReleaseStageSummary};
pub use software_update::{find_winget_package_executable, WindowsSoftwareUpdateProvider};
pub use system_cleanup::WindowsSystemCleanup;
pub use win11_debloat_app_removal::{
    list_installed_win11_debloat_winget_ids, remove_selected_win11_debloat_winget_apps,
};
pub use win11_debloat_optional_features::{
    run_win11_debloat_optional_feature, Win11DebloatOptionalFeatureResult,
    Win11DebloatOptionalFeatureStepResult, WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
    WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION,
};
pub use windows_activation::WindowsActivationService;
pub use yara_maintenance::WindowsYaraMaintainer;
pub use yara_scan::{run_yara_worker, WindowsYaraScanner};
