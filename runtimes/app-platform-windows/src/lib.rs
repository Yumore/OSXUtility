mod android_adaptation_drafts;
mod android_adb_settings;
mod android_data_directory;
mod android_usb_devices;
mod android_usb_driver_installer;
mod appx_deployment;
mod audit_report;
mod auto_update_task;
mod background_task_log;
mod ccleaner_builtin_rules;
mod ccleaner_cache_migration;
mod ccleaner_default_associations;
mod ccleaner_download_organizer;
mod ccleaner_rule_estimate;
mod ccleaner_rule_store;
mod ccleaner_softlink;
mod ccleaner_space_usage;
mod ccleaner_uninstall_force;
mod ccleaner_uninstall_leftovers;
mod ccleaner_uninstall_operation;
mod ccleaner_uninstall_service;
mod cleanup_audit;
mod cleanup_operation;
mod compute_sharing;
mod context_menu_audit;
mod defender_status;
mod delivery_optimization_cleanup;
mod downloads_review;
mod drive_roots;
mod duplicate_file_scan;
mod electron_safe_storage;
mod empty_directory_cleanup;
mod high_resource_process;
mod hosts_update;
mod installed_applications;
mod invalid_shortcut_scan;
mod just_clean_audit;
mod kudu_app_privacy;
mod kudu_boot_trace;
mod kudu_breach_monitor;
mod kudu_cloud;
pub(crate) mod kudu_cloud_logging;
mod kudu_config;
mod kudu_context_menu;
mod kudu_cve_scanner;
mod kudu_database_optimizer;
mod kudu_debloater;
mod kudu_disk_analyzer;
mod kudu_disk_bitlocker;
mod kudu_disk_history;
mod kudu_disk_inventory;
mod kudu_disk_maintenance;
mod kudu_disk_repair;
mod kudu_disk_trim;
mod kudu_driver_manager;
mod kudu_duplicates;
mod kudu_empty_folders;
mod kudu_environment_cleaner;
mod kudu_file_lock;
mod kudu_file_shredder;
mod kudu_firewall_audit;
mod kudu_game_mode;
mod kudu_gpu_restart;
mod kudu_history;
mod kudu_large_files;
mod kudu_leftovers;
mod kudu_metrics;
mod kudu_network_cleanup;
mod kudu_performance_monitor;
mod kudu_privacy_shield;
mod kudu_programs;
mod kudu_recovery;
mod kudu_recycle_bin;
mod kudu_registry_backup;
mod kudu_registry_cleaner;
mod kudu_restore_point;
mod kudu_schedule;
mod kudu_schedule_workflow;
mod kudu_service_manager;
mod kudu_smartctl;
mod kudu_software_updater;
mod kudu_startup;
mod kudu_startup_actions;
mod kudu_storage_history;
mod kudu_system_cleaner;
mod kudu_task_scheduler;
mod kudu_telemetry;
mod kudu_threat_monitor;
mod kudu_winre_status;
mod large_file_scan;
mod malware_actions;
mod open_resource_search;
mod portable_migration;
mod rootkit_audit;
mod scheduled_cleanup_preset;
mod scheduled_cleanup_task;
mod scheduled_cleanup_uninstall;
mod sha256;
mod software_move;
mod software_uninstall_inventory;
mod stale_uninstall_registry;
mod system_metrics;
mod system_process_log;
mod user_data_migration;
mod win11_debloat_apply;
mod win11_debloat_apps;
mod win11_debloat_backup_store;
mod win11_debloat_catalog;
mod win11_debloat_dism;
mod win11_debloat_edge;
mod win11_debloat_registry;
mod win11_debloat_restore;
mod win11_debloat_restore_point;
mod win11_debloat_start_menu;
mod win11_debloat_state;
mod win11_debloat_store_suggestions;
mod win11_debloat_telemetry_tasks;
mod win11_upgrade_compatibility;
mod windows_activation;
mod windows_clear;
#[cfg(windows)]
mod windows_kudu_performance_sensors;
#[cfg(windows)]
mod windows_performance_counters;
mod windows_platform;
mod windows_version;

pub use android_adaptation_drafts::{
    AndroidAdaptationDraftEnvelope, AndroidAdaptationDraftSummary,
    WindowsAndroidAdaptationDraftStore,
};
pub use android_adb_settings::WindowsAndroidAdbSettingsStore;
pub use android_data_directory::{
    AndroidBackupSummary, AndroidLegacyBackupDiscovery, WindowsAndroidBackupStore,
};
pub use android_usb_devices::{AndroidUsbDevice, AndroidUsbDeviceHealth, WindowsAndroidUsbDevices};
pub use android_usb_driver_installer::{
    AndroidUsbDriverInstallResult, WindowsAndroidUsbDriverInstaller,
};
pub use appx_deployment::WindowsAppInstallerBootstrap;
pub use audit_report::WindowsAuditReportWriter;
pub use auto_update_task::WindowsAutoUpdateTaskManager;
pub use background_task_log::WindowsBackgroundTaskLogWriter;
pub use ccleaner_builtin_rules::{
    import_legacy_ccleaner_rule_state, load_default_ccleaner_rules,
    load_default_ccleaner_rules_with_state, save_default_ccleaner_rule_state,
};
pub use ccleaner_cache_migration::WindowsCcleanerCacheMigration;
pub use ccleaner_default_associations::{
    restore_default_explorer_associations, CCLEANER_ASSOCIATIONS_CONFIRMATION,
};
pub use ccleaner_download_organizer::WindowsCCleanerDownloadOrganizer;
pub use ccleaner_rule_estimate::WindowsCcleanerRuleEstimator;
pub use ccleaner_rule_store::{CachedRulePack, RulePackDownloadOutcome, WindowsCcleanerRuleStore};
pub use ccleaner_softlink::WindowsCcleanerSoftlink;
pub use ccleaner_space_usage::WindowsCCleanerSpaceUsageProvider;
pub use ccleaner_uninstall_force::{
    run_ccleaner_force_uninstall_review, CcleanerForceUninstallReview,
};
pub use ccleaner_uninstall_leftovers::scan_ccleaner_uninstall_leftovers;
pub use ccleaner_uninstall_operation::{
    quarantine_ccleaner_uninstall_leftovers, restore_ccleaner_uninstall_leftovers,
};
pub use cleanup_audit::WindowsCleanupAudit;
pub use cleanup_operation::WindowsCleanupExecutor;
pub use compute_sharing::WindowsComputeSharing;
pub use context_menu_audit::{WindowsContextMenuMaintenance, WindowsContextMenuScanner};
pub use defender_status::WindowsDefenderStatus;
pub use delivery_optimization_cleanup::{
    clean_delivery_optimization_cache, DeliveryOptimizationCleanupResult,
};
pub use downloads_review::{
    kudu_native_cleanup_allowed, load_kudu_close_browsers_before_clean, WindowsDownloadsReview,
};
pub use drive_roots::WindowsDriveRoots;
pub use duplicate_file_scan::WindowsDuplicateFileScanner;
pub use empty_directory_cleanup::WindowsEmptyDirectoryManager;
pub use high_resource_process::{
    WindowsHighResourceProcessScanner, WindowsProcessProvider, WindowsProcessRemediationProvider,
};
pub use hosts_update::{
    download_https_to_writer_with_options, download_kudu_yara_rule_bundle,
    preview_hosts_update_from_entries, read_local_hosts_file, validate_hosts_update_request_path,
    validate_hosts_update_result_path, write_hosts_update_failure_report, WindowsHostsUpdater,
};
pub use installed_applications::WindowsInstalledApplications;
pub use invalid_shortcut_scan::WindowsInvalidShortcutScanner;
pub use just_clean_audit::{
    WindowsJustCleanStage1Audit, WindowsJustCleanStage1ExtrasAudit,
    WindowsJustCleanStage2UpdateCacheAudit, WindowsJustCleanStage3Audit,
    WindowsJustCleanStage4Audit,
};
pub use kudu_app_privacy::WindowsKuduAppPrivacy;
pub use kudu_breach_monitor::WindowsKuduBreachMonitorProvider;
pub use kudu_cloud::WindowsKuduCloudAgent;
pub(crate) use kudu_cloud::{discover_cloud_api_base_url_readonly, request_http};
pub use kudu_config::kudu_user_data_directory;
pub use kudu_config::WindowsKuduSettingsStore;
pub use kudu_context_menu::WindowsKuduContextMenuProvider;
pub use kudu_cve_scanner::{KuduCveCloudCredentials, WindowsKuduCveScanner};
pub use kudu_database_optimizer::{discover_kudu_database_actions, optimize_kudu_database};
pub use kudu_debloater::WindowsKuduDebloater;
pub use kudu_disk_analyzer::WindowsKuduDiskAnalyzer;
pub use kudu_disk_maintenance::WindowsKuduDiskMaintenance;
pub use kudu_disk_repair::WindowsKuduDiskRepair;
pub use kudu_driver_manager::{resolve_kudu_driver_backup_root, WindowsKuduDriverManager};
pub use kudu_duplicates::WindowsKuduDuplicateFinder;
pub use kudu_empty_folders::WindowsKuduEmptyFolderCleaner;
pub use kudu_environment_cleaner::{
    discover_kudu_environment_actions, remove_kudu_environment_entry,
};
pub use kudu_file_shredder::WindowsKuduFileShredder;
pub use kudu_firewall_audit::WindowsKuduFirewallAudit;
pub use kudu_game_mode::WindowsKuduGameMode;
pub use kudu_gpu_restart::WindowsKuduGpuRestart;
pub use kudu_history::WindowsKuduHistory;
pub use kudu_large_files::WindowsKuduLargeFileFinder;
pub use kudu_leftovers::WindowsKuduLeftoversScanner;
pub use kudu_metrics::WindowsKuduMetrics;
pub use kudu_network_cleanup::WindowsKuduNetworkCleanup;
pub use kudu_performance_monitor::WindowsKuduPerformanceMonitor;
pub use kudu_privacy_shield::WindowsKuduPrivacyShield;
pub use kudu_programs::WindowsKuduPrograms;
pub use kudu_recovery::WindowsKuduRecovery;
pub use kudu_recycle_bin::WindowsKuduRecycleBinProvider;
pub use kudu_registry_backup::WindowsKuduRegistryBackup;
pub use kudu_registry_cleaner::{WindowsKuduRegistryCleaner, WindowsKuduRegistryCleanerSafety};
pub use kudu_restore_point::WindowsKuduRestorePoint;
pub use kudu_schedule::{
    WindowsKuduScheduleClock, WindowsKuduScheduleEnvironment, WindowsKuduScheduleRuntimeProvider,
    WindowsKuduScheduleStore,
};
pub use kudu_schedule_workflow::kudu_schedule_cleaner_subcategory_matches;
pub use kudu_service_manager::WindowsKuduServiceManager;
pub use kudu_software_updater::WindowsKuduSoftwareUpdater;
pub use kudu_startup::WindowsKuduStartup;
pub use kudu_storage_history::WindowsKuduStorageHistory;
pub use kudu_system_cleaner::WindowsKuduSystemCleaner;
pub(crate) use kudu_threat_monitor::{
    download_and_update_blacklist, ThreatBlacklistStore, ThreatMonitorProvider,
    WindowsKuduThreatMonitorProvider,
};
pub use kudu_winre_status::WindowsKuduWinReStatus;
pub use large_file_scan::WindowsLargeFileScanner;
pub use malware_actions::WindowsMalwareActionProvider;
pub use open_resource_search::WindowsOpenResourceSearcher;
pub use portable_migration::WindowsPortableMigrationExecutor;
pub use rootkit_audit::WindowsRootkitAudit;
pub use scheduled_cleanup_preset::WindowsScheduledCleanupPresetStore;
pub use scheduled_cleanup_task::{ScheduledCleanupTask, WindowsScheduledCleanupTaskManager};
pub use scheduled_cleanup_uninstall::{
    ScheduledStandardUninstallSummary, WindowsScheduledStandardUninstaller,
};
pub use sha256::{sha256_bytes, sha256_file};
pub use software_move::{validate_software_move_target, WindowsSoftwareDirectoryScanner};
pub use software_uninstall_inventory::{
    scan_kudu_uninstaller_inventory, scan_software_uninstall_inventory,
};
pub use stale_uninstall_registry::WindowsStaleUninstallScanner;
pub use system_metrics::WindowsSystemMetrics;
pub use system_process_log::{
    append_system_process_log, run_hidden_output, SystemProcessLogCapture,
};
pub use user_data_migration::WindowsUserDataMigration;
pub use win11_debloat_apply::{
    apply_win11_debloat_registry_operations,
    apply_win11_debloat_registry_operations_with_telemetry, restart_windows_explorer,
    WIN11_DEBLOAT_APPLY_CONFIRMATION,
};
pub use win11_debloat_apps::{
    list_current_user_win11_debloat_appx_names, remove_selected_kudu_bloatware_appx_apps,
    remove_selected_kudu_bloatware_appx_apps_with_options_and_progress,
    remove_selected_kudu_bloatware_appx_apps_with_progress,
    remove_selected_win11_debloat_appx_apps, remove_selected_win11_debloat_appx_apps_for_scope,
    remove_selected_win11_debloat_widgets, Win11DebloatAppRemovalScope,
    Win11DebloatAppxRemovalResult, Win11DebloatAppxRemovalStatus,
    KUDU_BLOATWARE_PROVISIONED_REMOVE_CONFIRMATION, KUDU_BLOATWARE_REMOVE_CONFIRMATION,
    WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION, WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION,
};
pub use win11_debloat_backup_store::{
    capture_and_save_registry_backup, delete_registry_backup, inspect_registry_backup,
    list_registry_backups, Win11DebloatBackupListEntry, DELETE_BACKUP_CONFIRMATION,
};
pub use win11_debloat_catalog::{Win11DebloatResources, WindowsWin11DebloatCatalog};
pub use win11_debloat_edge::{force_remove_microsoft_edge, WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION};
pub use win11_debloat_registry::{
    capture_ccleaner_registry_snapshot, capture_win11_debloat_registry_snapshots,
    is_safe_ccleaner_registry_target,
};
pub use win11_debloat_restore::{
    delete_ccleaner_registry_target, preview_win11_debloat_registry_restore,
    restore_ccleaner_registry_snapshot, restore_win11_debloat_registry_backup,
    Win11DebloatRegistryRestoreChange, Win11DebloatRegistryRestoreDiff,
    Win11DebloatRegistryRestoreOutcome,
};
pub(crate) use win11_debloat_restore::{
    restore_ccleaner_association_snapshots, restore_ccleaner_service_registry_snapshot,
};
pub use win11_debloat_restore_point::{
    create_system_restore_point, create_win11_debloat_system_restore_point,
    WIN11_DEBLOAT_RESTORE_POINT_DESCRIPTION,
};
pub use win11_debloat_start_menu::{
    apply_win11_debloat_start_menu, Win11DebloatStartMenuAction, Win11DebloatStartMenuItemResult,
    Win11DebloatStartMenuScope, WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION,
    WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION,
    WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION,
    WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION,
};
pub use win11_debloat_state::{
    detect_win11_debloat_special_feature_states, is_win11_debloat_registry_feature_applied,
};
pub use win11_debloat_store_suggestions::{
    apply_win11_debloat_store_suggestions, inspect_win11_debloat_store_suggestions_state,
    restore_win11_debloat_store_suggestions, WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
    WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
};
pub use win11_debloat_telemetry_tasks::{
    capture_win11_debloat_telemetry_task_states, disable_win11_debloat_telemetry_task_states,
    ensure_win11_debloat_telemetry_task_states_current,
    restore_win11_debloat_telemetry_task_states,
};
pub use win11_upgrade_compatibility::WindowsWin11UpgradeCompatibility;
pub use windows_activation::WindowsActivation;
pub use windows_clear::{
    windows_clear_default_copy_settings, windows_clear_default_scan_sources,
    windows_clear_default_target_root, WindowsClearFolderScanner, WindowsClearMigration,
    WindowsClearSettings,
};
pub use windows_platform::WindowsPlatform;
pub use windows_version::WindowsVersion;
