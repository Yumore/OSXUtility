#[path = "features/android/android_adaptation_drafts.rs"]
mod android_adaptation_drafts;
#[path = "features/android/android_adb_settings.rs"]
mod android_adb_settings;
#[path = "features/android/android_usb_devices.rs"]
mod android_usb_devices;
#[path = "features/android/android_usb_driver_installer.rs"]
mod android_usb_driver_installer;
#[path = "features/applications/appx_deployment.rs"]
mod appx_deployment;
#[path = "features/monitoring/audit_report.rs"]
mod audit_report;
#[path = "features/updates/auto_update_task.rs"]
mod auto_update_task;
#[path = "features/automation/background_task_log.rs"]
mod background_task_log;
#[path = "features/applications/ccleaner_application_autostart.rs"]
mod ccleaner_application_autostart;
#[path = "features/cleanup/ccleaner_builtin_rules.rs"]
mod ccleaner_builtin_rules;
#[path = "features/cleanup/ccleaner_config_directory.rs"]
mod ccleaner_config_directory;
#[path = "features/cleanup/legacy_ccleaner_config.rs"]
mod legacy_ccleaner_config;
#[path = "features/cleanup/legacy_ccleaner_config_migration.rs"]
mod legacy_ccleaner_config_migration;
#[path = "features/cleanup/ccleaner_cache_migration.rs"]
mod ccleaner_cache_migration;
#[path = "features/cleanup/ccleaner_default_associations.rs"]
mod ccleaner_default_associations;
#[path = "features/cleanup/ccleaner_download_organizer.rs"]
mod ccleaner_download_organizer;
#[path = "features/cleanup/ccleaner_rule_estimate.rs"]
mod ccleaner_rule_estimate;
#[path = "features/cleanup/ccleaner_rule_execution.rs"]
mod ccleaner_rule_execution;
#[path = "features/cleanup/ccleaner_rule_manager.rs"]
mod ccleaner_rule_manager;
#[path = "features/cleanup/ccleaner_rule_store.rs"]
mod ccleaner_rule_store;
#[path = "features/cleanup/ccleaner_softlink.rs"]
mod ccleaner_softlink;
#[path = "features/cleanup/ccleaner_space_usage.rs"]
mod ccleaner_space_usage;
#[path = "features/applications/ccleaner_uninstall_force.rs"]
mod ccleaner_uninstall_force;
#[path = "features/applications/ccleaner_uninstall_leftovers.rs"]
mod ccleaner_uninstall_leftovers;
#[path = "features/applications/ccleaner_uninstall_operation.rs"]
mod ccleaner_uninstall_operation;
#[path = "features/applications/ccleaner_uninstall_service.rs"]
mod ccleaner_uninstall_service;
#[path = "features/cleanup/cleanup_audit.rs"]
mod cleanup_audit;
#[path = "features/cleanup/cleanup_operation.rs"]
mod cleanup_operation;
#[path = "features/monitoring/compute_sharing.rs"]
mod compute_sharing;
#[path = "features/system/context_menu_audit.rs"]
mod context_menu_audit;
#[path = "features/security/defender_status.rs"]
mod defender_status;
#[path = "features/cleanup/delivery_optimization_cleanup.rs"]
mod delivery_optimization_cleanup;
#[path = "features/storage/downloads_review.rs"]
mod downloads_review;
#[path = "features/storage/drive_roots.rs"]
mod drive_roots;
#[path = "features/storage/duplicate_file_scan.rs"]
mod duplicate_file_scan;
#[path = "features/security/electron_safe_storage.rs"]
mod electron_safe_storage;
#[path = "features/cleanup/empty_directory_cleanup.rs"]
mod empty_directory_cleanup;
#[path = "features/monitoring/high_resource_process.rs"]
mod high_resource_process;
#[path = "features/network/hosts_update.rs"]
mod hosts_update;
#[path = "features/applications/installed_applications.rs"]
mod installed_applications;
#[path = "features/cleanup/invalid_shortcut_scan.rs"]
mod invalid_shortcut_scan;
#[path = "features/cleanup/just_clean_audit.rs"]
mod just_clean_audit;
#[path = "features/security/kudu_app_privacy.rs"]
mod kudu_app_privacy;
#[path = "features/monitoring/kudu_boot_trace.rs"]
mod kudu_boot_trace;
#[path = "features/security/kudu_breach_monitor.rs"]
mod kudu_breach_monitor;
#[path = "features/network/kudu_cloud.rs"]
mod kudu_cloud;
#[path = "features/network/kudu_cloud_logging.rs"]
pub(crate) mod kudu_cloud_logging;
#[path = "features/shared/kudu_config.rs"]
mod kudu_config;
#[path = "features/system/kudu_context_menu.rs"]
mod kudu_context_menu;
#[path = "features/security/kudu_cve_scanner.rs"]
mod kudu_cve_scanner;
#[path = "features/storage/kudu_database_optimizer.rs"]
mod kudu_database_optimizer;
#[path = "features/debloat/kudu_debloater.rs"]
mod kudu_debloater;
#[path = "features/storage/kudu_disk_analyzer.rs"]
mod kudu_disk_analyzer;
#[path = "features/storage/kudu_disk_bitlocker.rs"]
mod kudu_disk_bitlocker;
#[path = "features/storage/kudu_disk_history.rs"]
mod kudu_disk_history;
#[path = "features/storage/kudu_disk_inventory.rs"]
mod kudu_disk_inventory;
#[path = "features/storage/kudu_disk_maintenance.rs"]
mod kudu_disk_maintenance;
#[path = "features/storage/kudu_disk_repair.rs"]
mod kudu_disk_repair;
#[path = "features/storage/kudu_disk_trim.rs"]
mod kudu_disk_trim;
#[path = "features/system/kudu_driver_manager.rs"]
mod kudu_driver_manager;
#[path = "features/storage/kudu_duplicates.rs"]
mod kudu_duplicates;
#[path = "features/storage/kudu_empty_folders.rs"]
mod kudu_empty_folders;
#[path = "features/cleanup/kudu_environment_cleaner.rs"]
mod kudu_environment_cleaner;
#[path = "features/storage/kudu_file_lock.rs"]
mod kudu_file_lock;
#[path = "features/storage/kudu_file_shredder.rs"]
mod kudu_file_shredder;
#[path = "features/security/kudu_firewall_audit.rs"]
mod kudu_firewall_audit;
#[path = "features/automation/kudu_game_mode.rs"]
mod kudu_game_mode;
#[path = "features/monitoring/kudu_gpu_restart.rs"]
mod kudu_gpu_restart;
#[path = "features/monitoring/kudu_history.rs"]
mod kudu_history;
#[path = "features/storage/kudu_large_files.rs"]
mod kudu_large_files;
#[path = "features/cleanup/kudu_leftovers.rs"]
mod kudu_leftovers;
#[path = "features/monitoring/kudu_metrics.rs"]
mod kudu_metrics;
#[path = "features/cleanup/kudu_network_cleanup.rs"]
mod kudu_network_cleanup;
#[path = "features/monitoring/kudu_performance_monitor.rs"]
mod kudu_performance_monitor;
#[path = "features/security/kudu_privacy_shield.rs"]
mod kudu_privacy_shield;
#[path = "features/cleanup/kudu_privacy_traces.rs"]
mod kudu_privacy_traces;
#[path = "features/applications/kudu_programs.rs"]
mod kudu_programs;
#[path = "features/system/kudu_recovery.rs"]
mod kudu_recovery;
#[path = "features/cleanup/kudu_recycle_bin.rs"]
mod kudu_recycle_bin;
#[path = "features/system/kudu_registry_backup.rs"]
mod kudu_registry_backup;
#[path = "features/cleanup/kudu_registry_cleaner.rs"]
mod kudu_registry_cleaner;
#[path = "features/system/kudu_restore_point.rs"]
mod kudu_restore_point;
#[path = "features/automation/kudu_schedule.rs"]
mod kudu_schedule;
#[path = "features/automation/kudu_schedule_workflow.rs"]
mod kudu_schedule_workflow;
#[path = "features/system/kudu_service_manager.rs"]
mod kudu_service_manager;
#[path = "features/storage/kudu_smartctl.rs"]
mod kudu_smartctl;
#[path = "features/updates/kudu_software_updater.rs"]
mod kudu_software_updater;
#[path = "features/automation/kudu_startup.rs"]
mod kudu_startup;
#[path = "features/automation/kudu_startup_actions.rs"]
mod kudu_startup_actions;
#[path = "features/storage/kudu_storage_history.rs"]
mod kudu_storage_history;
#[path = "features/cleanup/kudu_system_cleaner.rs"]
mod kudu_system_cleaner;
#[path = "features/automation/kudu_task_scheduler.rs"]
mod kudu_task_scheduler;
#[path = "features/monitoring/kudu_telemetry.rs"]
mod kudu_telemetry;
#[path = "features/security/kudu_threat_monitor.rs"]
mod kudu_threat_monitor;
#[path = "features/system/kudu_winre_status.rs"]
mod kudu_winre_status;
#[path = "features/storage/large_file_scan.rs"]
mod large_file_scan;
#[path = "features/security/malware_actions.rs"]
mod malware_actions;
#[path = "features/shared/open_resource_search.rs"]
mod open_resource_search;
#[path = "features/system/portable_migration.rs"]
mod portable_migration;
#[path = "features/security/rootkit_audit.rs"]
mod rootkit_audit;
#[path = "features/cleanup/scheduled_cleanup_preset.rs"]
mod scheduled_cleanup_preset;
#[path = "features/cleanup/scheduled_cleanup_task.rs"]
mod scheduled_cleanup_task;
#[path = "features/applications/scheduled_cleanup_uninstall.rs"]
mod scheduled_cleanup_uninstall;
#[path = "features/shared/sha256.rs"]
mod sha256;
#[path = "features/applications/software_move.rs"]
mod software_move;
#[path = "features/applications/software_uninstall_inventory.rs"]
mod software_uninstall_inventory;
#[path = "features/applications/stale_uninstall_registry.rs"]
mod stale_uninstall_registry;
#[path = "features/monitoring/system_metrics.rs"]
mod system_metrics;
#[path = "features/monitoring/system_process_log.rs"]
mod system_process_log;
#[path = "features/system/user_data_migration.rs"]
mod user_data_migration;
#[path = "features/debloat/win11_debloat_apply.rs"]
mod win11_debloat_apply;
#[path = "features/debloat/win11_debloat_apps.rs"]
mod win11_debloat_apps;
#[path = "features/debloat/win11_debloat_backup_store.rs"]
mod win11_debloat_backup_store;
#[path = "features/debloat/win11_debloat_catalog.rs"]
mod win11_debloat_catalog;
#[path = "features/debloat/win11_debloat_dism.rs"]
mod win11_debloat_dism;
#[path = "features/debloat/win11_debloat_edge.rs"]
mod win11_debloat_edge;
#[path = "features/debloat/win11_debloat_registry.rs"]
mod win11_debloat_registry;
#[path = "features/debloat/win11_debloat_restore.rs"]
mod win11_debloat_restore;
#[path = "features/debloat/win11_debloat_restore_point.rs"]
mod win11_debloat_restore_point;
#[path = "features/debloat/win11_debloat_start_menu.rs"]
mod win11_debloat_start_menu;
#[path = "features/debloat/win11_debloat_state.rs"]
mod win11_debloat_state;
#[path = "features/debloat/win11_debloat_store_suggestions.rs"]
mod win11_debloat_store_suggestions;
#[path = "features/debloat/win11_debloat_telemetry_tasks.rs"]
mod win11_debloat_telemetry_tasks;
#[path = "features/updates/win11_upgrade_compatibility.rs"]
mod win11_upgrade_compatibility;
#[path = "features/system/windows_activation.rs"]
mod windows_activation;
#[path = "features/system/windows_notification_identity.rs"]
mod windows_notification_identity;
#[path = "features/cleanup/windows_clear.rs"]
mod windows_clear;
#[cfg(windows)]
#[path = "features/monitoring/windows_kudu_performance_sensors.rs"]
mod windows_kudu_performance_sensors;
#[cfg(windows)]
#[path = "features/monitoring/windows_performance_counters.rs"]
mod windows_performance_counters;
#[path = "features/platform/windows_platform.rs"]
mod windows_platform;
#[path = "features/system/windows_version.rs"]
mod windows_version;

pub use android_adaptation_drafts::{
    AndroidAdaptationDraftEnvelope, AndroidAdaptationDraftSummary,
    WindowsAndroidAdaptationDraftStore,
};
pub use android_adb_settings::WindowsAndroidAdbSettingsStore;
pub use android_usb_devices::{AndroidUsbDevice, AndroidUsbDeviceHealth, WindowsAndroidUsbDevices};
pub use android_usb_driver_installer::{
    AndroidUsbDriverInstallResult, WindowsAndroidUsbDriverInstaller,
};
pub use app_android_backup::{
    AndroidBackupStore as WindowsAndroidBackupStore, AndroidBackupSummary,
    AndroidLegacyBackupDiscovery,
};
pub use appx_deployment::WindowsAppInstallerBootstrap;
pub use audit_report::WindowsAuditReportWriter;
pub use auto_update_task::WindowsAutoUpdateTaskManager;
pub use background_task_log::WindowsBackgroundTaskLogWriter;
pub use ccleaner_application_autostart::register_current_application as register_ccleaner_application_autostart;
pub use ccleaner_application_autostart::set_current_application_autostart as set_osxutility_application_autostart;
pub use ccleaner_builtin_rules::{
    apply_imported_ccleaner_rule_state, default_ccleaner_rule_import_identities,
    import_legacy_ccleaner_rule_state, import_legacy_ccleaner_rule_type_order,
    load_ccleaner_rule_manager_preferences, load_custom_ccleaner_rules,
    load_default_ccleaner_rules, load_default_ccleaner_rules_for_manager,
    load_default_ccleaner_rules_with_state, save_ccleaner_rule_manager_preferences,
    save_custom_ccleaner_rules, save_default_ccleaner_rule_state,
};
pub use ccleaner_config_directory::{
    current_ccleaner_data_directory, set_ccleaner_data_directory,
    CCLEANER_DIRECTORY_LOCATOR_UPDATE_STAGE,
};
pub use legacy_ccleaner_config::{read_legacy_ccleaner_config_file, LegacyCcleanerConfigFile};
pub use legacy_ccleaner_config_migration::{
    inspect_legacy_ccleaner_configuration, migrate_legacy_ccleaner_configuration,
    read_legacy_ccleaner_migration_acknowledged, LegacyCcleanerConfigMigrationAudit,
    LegacyCcleanerConfigMigrationEntry, LegacyCcleanerConfigMigrationFailure,
    LegacyCcleanerConfigMigrationReport,
};
pub use ccleaner_cache_migration::WindowsCcleanerCacheMigration;
pub use ccleaner_default_associations::{
    restore_default_explorer_associations, CCLEANER_ASSOCIATIONS_CONFIRMATION,
};
pub use ccleaner_download_organizer::WindowsCCleanerDownloadOrganizer;
pub use ccleaner_rule_estimate::WindowsCcleanerRuleEstimator;
pub use ccleaner_rule_execution::WindowsCcleanerRuleExecutionProvider;
pub use ccleaner_rule_manager::WindowsCcleanerRuleManager;
pub use ccleaner_rule_store::{
    CachedRulePack, RulePackDownloadOutcome, RulePackImportOutcome, WindowsCcleanerRuleStore,
};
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
    windows_is_elevated, WindowsHighResourceProcessScanner, WindowsProcessProvider,
    WindowsProcessRemediationProvider,
};
pub use hosts_update::{
    decode_hosts_backup, hosts_backup_directory, hosts_system_file, restore_hosts_backup,
    download_https_to_writer_with_options, download_kudu_yara_rule_bundle,
    download_kudu_yara_rule_bundle_with_version, preview_hosts_update_from_entries,
    read_local_hosts_file, validate_hosts_update_request_path, validate_hosts_update_result_path,
    write_hosts_update_failure_report, KuduYaraRuleBundleDownload, WindowsHostsUpdater,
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
pub use kudu_privacy_traces::WindowsKuduPrivacyTraces;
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
pub use stale_uninstall_registry::{
    WindowsStaleUninstallMaintenance, WindowsStaleUninstallScanner,
};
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
pub use windows_notification_identity::{
    ensure_windows_notification_identity, WINDOWS_NOTIFICATION_APP_ID,
};
pub use windows_clear::{
    windows_clear_default_copy_settings, windows_clear_default_scan_sources,
    windows_clear_default_target_root, WindowsClearFolderScanner, WindowsClearMigration,
    WindowsClearSettings,
};
pub use windows_platform::WindowsPlatform;
pub use windows_version::WindowsVersion;
