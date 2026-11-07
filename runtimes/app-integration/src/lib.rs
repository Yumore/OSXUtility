mod android_adaptation;
mod android_adb;
mod android_app_update;
mod android_backup;
mod android_cleanup;
mod android_device_session;
mod android_diagnostics;
mod android_finalize;
mod android_notification_channels;
mod android_page_identity;
mod android_platform_tools;
mod android_quickapps;
mod android_recipe_catalog;
mod android_recipe_runner;
mod android_status;
mod android_ui_automation;
mod android_ui_hierarchy;
mod android_window_identity;
mod clamav_runtime;
mod clamav_scan;
mod command_spec;
mod component_store_cleanup;
mod defender_management;
mod defender_scan;
mod definition_update;
#[cfg(windows)]
mod kudu_malware_scan;
mod kudu_system_managed_cleanup;
mod process_result;
mod process_runner;
mod release_archive;
mod release_package;
mod software_update;
mod system_cleanup;
mod win11_debloat_app_removal;
mod win11_debloat_optional_features;
mod windows_activation;
mod windows_http;
mod yara_maintenance;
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
