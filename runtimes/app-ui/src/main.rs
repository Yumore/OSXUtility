#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app_core::audit_report::AuditReportWriter;
use app_core::cleanup_audit::CleanupAuditProvider;
use app_core::defender_status::DefenderStatusProvider;
use app_core::installed_applications::InstalledApplicationsProvider;
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_leftovers::{KuduLeftoversCleaner, KuduLeftoversScanner};
use app_core::kudu_recovery::KuduRecoveryProvider;
use app_core::kudu_registry_backup::KuduRegistryBackupProvider;
use app_core::kudu_registry_cleaner::KuduRegistryCleanerProvider;
use app_core::platform::PlatformInfo;
use app_core::portable_migration::PortableMigrationExecutor;
use app_core::software_move::SoftwareDirectoryScanner;
use app_core::system_audit::SystemMetricsProvider;
use app_core::user_data_migration::UserDataMigrationProvider;
use app_core::windows_version::WindowsVersionProvider;
use app_integration::WindowsActivationService;
use app_integration::WindowsClamAvScanner;
use app_integration::WindowsComponentStoreCleanup;
use app_integration::WindowsDefenderManagement;
use app_integration::WindowsDefenderScanner;
use app_integration::WindowsDefinitionUpdater;
use app_integration::WindowsKuduMalwareScanner;
use app_integration::WindowsKuduSystemManagedCleanup;
use app_integration::WindowsSoftwareUpdateProvider;
use app_integration::WindowsSystemCleanup;
use app_integration::WindowsYaraMaintainer;
use app_integration::WindowsYaraScanner;
use app_platform_windows::{
    WindowsActivation, WindowsAuditReportWriter, WindowsCCleanerDownloadOrganizer,
    WindowsCCleanerSpaceUsageProvider, WindowsCcleanerCacheMigration, WindowsCcleanerSoftlink,
    WindowsCleanupAudit, WindowsCleanupExecutor, WindowsClearFolderScanner, WindowsClearMigration,
    WindowsClearSettings, WindowsComputeSharing, WindowsContextMenuMaintenance,
    WindowsContextMenuScanner, WindowsDefenderStatus, WindowsDownloadsReview, WindowsDriveRoots,
    WindowsDuplicateFileScanner, WindowsHighResourceProcessScanner, WindowsHostsUpdater,
    WindowsInstalledApplications, WindowsInvalidShortcutScanner, WindowsJustCleanStage1Audit,
    WindowsJustCleanStage1ExtrasAudit, WindowsJustCleanStage2UpdateCacheAudit,
    WindowsJustCleanStage3Audit, WindowsJustCleanStage4Audit, WindowsKuduAppPrivacy,
    WindowsKuduBreachMonitorProvider, WindowsKuduCloudAgent, WindowsKuduContextMenuProvider,
    WindowsKuduDebloater, WindowsKuduDiskAnalyzer, WindowsKuduDiskMaintenance,
    WindowsKuduDiskRepair, WindowsKuduDriverManager, WindowsKuduDuplicateFinder,
    WindowsKuduEmptyFolderCleaner, WindowsKuduFileShredder, WindowsKuduFirewallAudit,
    WindowsKuduGameMode, WindowsKuduHistory, WindowsKuduLargeFileFinder,
    WindowsKuduLeftoversScanner, WindowsKuduNetworkCleanup, WindowsKuduPerformanceMonitor,
    WindowsKuduPrivacyShield, WindowsKuduRecovery, WindowsKuduRecycleBinProvider,
    WindowsKuduRegistryBackup, WindowsKuduRegistryCleaner, WindowsKuduScheduleClock,
    WindowsKuduScheduleEnvironment, WindowsKuduScheduleRuntimeProvider, WindowsKuduScheduleStore,
    WindowsKuduServiceManager, WindowsKuduSettingsStore, WindowsKuduSoftwareUpdater,
    WindowsKuduStartup, WindowsKuduStorageHistory, WindowsKuduSystemCleaner,
    WindowsLargeFileScanner, WindowsMalwareActionProvider, WindowsOpenResourceSearcher,
    WindowsPlatform, WindowsPortableMigrationExecutor, WindowsProcessProvider,
    WindowsProcessRemediationProvider, WindowsRootkitAudit, WindowsScheduledCleanupTaskManager,
    WindowsSoftwareDirectoryScanner, WindowsStaleUninstallScanner, WindowsSystemMetrics,
    WindowsUserDataMigration, WindowsVersion, WindowsWin11DebloatCatalog,
    WindowsWin11UpgradeCompatibility,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    if !ensure_administrator() {
        return Ok(());
    }
    let platform = Arc::new(WindowsPlatform);
    let platform_info: Arc<dyn PlatformInfo> = platform.clone();
    let metrics_provider: Arc<dyn SystemMetricsProvider> = Arc::new(WindowsSystemMetrics);
    let defender_provider: Arc<dyn DefenderStatusProvider> = Arc::new(WindowsDefenderStatus);
    let windows_version_provider: Arc<dyn WindowsVersionProvider> = Arc::new(WindowsVersion);
    let applications_provider: Arc<dyn InstalledApplicationsProvider> =
        Arc::new(WindowsInstalledApplications);
    let cleanup_provider: Arc<dyn CleanupAuditProvider> = Arc::new(WindowsCleanupAudit);
    let just_clean_stage1_provider: Arc<dyn CleanupAuditProvider> =
        Arc::new(WindowsJustCleanStage1Audit);
    let just_clean_stage1_extras_provider: Arc<dyn CleanupAuditProvider> =
        Arc::new(WindowsJustCleanStage1ExtrasAudit);
    let just_clean_stage2_update_cache_provider: Arc<dyn CleanupAuditProvider> =
        Arc::new(WindowsJustCleanStage2UpdateCacheAudit);
    let just_clean_stage3_provider: Arc<dyn CleanupAuditProvider> =
        Arc::new(WindowsJustCleanStage3Audit);
    let just_clean_stage4_provider: Arc<dyn CleanupAuditProvider> =
        Arc::new(WindowsJustCleanStage4Audit);
    let cleanup_executor: Arc<dyn app_core::cleanup_operation::CleanupExecutor> =
        Arc::new(WindowsCleanupExecutor);
    let portable_migration_executor: Arc<dyn PortableMigrationExecutor> =
        Arc::new(WindowsPortableMigrationExecutor);
    let report_writer: Arc<dyn AuditReportWriter> = Arc::new(WindowsAuditReportWriter);
    let software_scanner: Arc<dyn SoftwareDirectoryScanner> =
        Arc::new(WindowsSoftwareDirectoryScanner);
    let user_data_migration: Arc<dyn UserDataMigrationProvider> =
        Arc::new(WindowsUserDataMigration);
    let defender_scanner: Arc<dyn app_core::defender_scan::DefenderScanner> =
        Arc::new(WindowsDefenderScanner::default());
    let clamav_scanner: Arc<dyn app_core::clamav_scan::ClamAvScanner> =
        Arc::new(WindowsClamAvScanner::default());
    let yara_scanner: Arc<dyn app_core::yara_scan::YaraScanner> =
        Arc::new(WindowsYaraScanner::default());
    let yara_maintainer: Arc<dyn app_core::yara_maintenance::YaraMaintainer> =
        Arc::new(WindowsYaraMaintainer::default());
    let security_operations = Arc::new(WindowsDefinitionUpdater::default());
    let definition_updater: Arc<dyn app_core::definition_update::DefinitionUpdater> =
        security_operations.clone();
    let combined_scanner: Arc<dyn app_core::combined_scan::CombinedScanner> = security_operations;
    let empty_directory_manager = Arc::new(app_platform_windows::WindowsEmptyDirectoryManager);
    let empty_directory_scanner: Arc<dyn app_core::empty_directory_cleanup::EmptyDirectoryScanner> =
        empty_directory_manager.clone();
    let empty_directory_remover: Arc<dyn app_core::empty_directory_cleanup::EmptyDirectoryRemover> =
        empty_directory_manager;
    let kudu_registry_backup_provider: Arc<dyn KuduRegistryBackupProvider> =
        Arc::new(WindowsKuduRegistryBackup);
    let kudu_recovery_provider: Arc<dyn KuduRecoveryProvider> = Arc::new(WindowsKuduRecovery);
    let kudu_privacy_shield_provider: Result<
        Arc<dyn app_core::kudu_privacy_shield::KuduPrivacyShieldProvider>,
        String,
    > = app_platform_windows::kudu_user_data_directory()
        .and_then(|directory| {
            WindowsKuduPrivacyShield::new(Arc::clone(&kudu_recovery_provider), directory)
        })
        .map(|provider| {
            Arc::new(provider) as Arc<dyn app_core::kudu_privacy_shield::KuduPrivacyShieldProvider>
        });
    let kudu_registry_cleaner_provider: Arc<dyn KuduRegistryCleanerProvider> =
        Arc::new(WindowsKuduRegistryCleaner::with_stores(
            Arc::clone(&kudu_registry_backup_provider),
            Arc::clone(&kudu_recovery_provider),
        ));
    let kudu_settings_provider: Arc<dyn app_core::kudu_config::KuduSettingsProvider> =
        Arc::new(WindowsKuduSettingsStore);
    let kudu_cloud_agent = Arc::new(WindowsKuduCloudAgent::new(Arc::clone(
        &kudu_settings_provider,
    )));
    let kudu_breach_monitor_provider: Arc<
        dyn app_core::kudu_breach_monitor::KuduBreachMonitorProvider,
    > = Arc::new(WindowsKuduBreachMonitorProvider::new(Arc::clone(
        &kudu_cloud_agent,
    )));
    let (kudu_driver_backup_root, kudu_driver_backup_root_error) =
        match resolve_kudu_backup_root(kudu_settings_provider.as_ref()) {
            Ok(path) => (path, None),
            Err(error) => (PathBuf::new(), Some(error)),
        };
    let kudu_driver_manager_provider: Arc<
        dyn app_core::kudu_driver_manager::KuduDriverManagerProvider,
    > = Arc::new(WindowsKuduDriverManager::new(
        Arc::clone(&kudu_settings_provider),
        kudu_driver_backup_root,
    ));
    let kudu_game_mode_provider = Arc::new(WindowsKuduGameMode);
    let kudu_schedule_host_busy = Arc::new(AtomicBool::new(false));
    let kudu_schedule_host_generation = Arc::new(AtomicU64::new(0));
    let schedule_store: Arc<dyn app_core::kudu_schedule::KuduScheduleStore> = Arc::new(
        WindowsKuduScheduleStore::new(Arc::clone(&kudu_settings_provider)),
    );
    let schedule_busy = Arc::clone(&kudu_schedule_host_busy);
    let schedule_generation = Arc::clone(&kudu_schedule_host_generation);
    let schedule_environment = Arc::new(WindowsKuduScheduleEnvironment::new(
        kudu_game_mode_provider.clone(),
        Arc::new(move || schedule_busy.load(std::sync::atomic::Ordering::Acquire)),
        Arc::new(move || schedule_generation.load(std::sync::atomic::Ordering::Acquire)),
    ));
    let kudu_schedule_runtime_provider = Arc::new(WindowsKuduScheduleRuntimeProvider::new(
        Arc::clone(&schedule_store),
        Arc::new(WindowsKuduScheduleClock),
        schedule_environment,
    ));
    let kudu_leftovers_instance = Arc::new(WindowsKuduLeftoversScanner::default());
    let kudu_leftovers_scanner: Arc<dyn KuduLeftoversScanner> = kudu_leftovers_instance.clone();
    let kudu_leftovers_cleaner: Arc<dyn KuduLeftoversCleaner> = kudu_leftovers_instance;
    let (kudu_malware_action_provider, kudu_malware_scan_provider) =
        match app_platform_windows::kudu_user_data_directory() {
            Ok(user_data_directory) => {
                let scan_roots = kudu_malware_scan_roots();
                let action_provider = Arc::new(WindowsMalwareActionProvider::new(
                    user_data_directory.clone(),
                    scan_roots
                        .iter()
                        .map(|root| PathBuf::from(&root.path))
                        .collect(),
                    Arc::clone(&kudu_settings_provider),
                ));
                let actions: Arc<dyn app_core::malware_actions::MalwareActionProvider> =
                    action_provider.clone();
                let registrar: Arc<dyn app_core::malware_actions::MalwareScanResultRegistrar> =
                    action_provider;
                match WindowsKuduMalwareScanner::new(
                    user_data_directory,
                    scan_roots,
                    Arc::clone(&kudu_settings_provider),
                    Arc::clone(&actions),
                    registrar,
                ) {
                    Ok(scanner) => (
                        Ok(actions),
                        Ok(Arc::new(scanner)
                            as Arc<
                                dyn app_core::malware_scan_core::KuduMalwareScanProvider,
                            >),
                    ),
                    Err(error) => (Err(error.clone()), Err(error)),
                }
            }
            Err(error) => (Err(error.clone()), Err(error)),
        };
    let ccleaner_softlink_provider: Arc<dyn app_core::ccleaner_softlink::CcleanerSoftlinkProvider> =
        Arc::new(WindowsCcleanerSoftlink);
    let ccleaner_cache_migration_provider: Arc<
        dyn app_core::ccleaner_cache_migration::CcleanerCacheMigrationProvider,
    > = Arc::new(WindowsCcleanerCacheMigration::new(Arc::clone(
        &ccleaner_softlink_provider,
    )));
    let ccleaner_space_usage_provider: Arc<
        dyn app_core::ccleaner_space_usage::CCleanerSpaceUsageProvider,
    > = Arc::new(WindowsCCleanerSpaceUsageProvider::default());
    app_ui::run(app_ui::AppServices {
        platform: platform_info,
        metrics_provider,
        defender_provider,
        windows_version_provider,
        applications_provider,
        cleanup_provider,
        just_clean_stage1_provider,
        just_clean_stage1_extras_provider,
        just_clean_stage2_update_cache_provider,
        just_clean_stage3_provider,
        just_clean_stage4_provider,
        report_writer,
        task_log_writer: Arc::new(app_platform_windows::WindowsBackgroundTaskLogWriter),
        software_scanner,
        windows_clear_scanner: Arc::new(WindowsClearFolderScanner),
        windows_clear_migration: Arc::new(WindowsClearMigration),
        windows_clear_settings_provider: Arc::new(WindowsClearSettings),
        windows_clear_sources: app_platform_windows::windows_clear_default_scan_sources(),
        windows_clear_target_root: app_platform_windows::windows_clear_default_target_root(),
        windows_clear_copy_settings: app_platform_windows::windows_clear_default_copy_settings(),
        user_data_migration,
        cleanup_executor,
        drive_roots_provider: Arc::new(WindowsDriveRoots),
        large_file_scanner: Arc::new(WindowsLargeFileScanner),
        downloads_review_provider: Arc::new(WindowsDownloadsReview::default()),
        ccleaner_download_organizer_provider: Arc::new(WindowsCCleanerDownloadOrganizer::default()),
        ccleaner_softlink_provider,
        ccleaner_cache_migration_provider,
        ccleaner_space_usage_provider,
        kudu_file_shredder_provider: Arc::new(WindowsKuduFileShredder::default()),
        kudu_app_privacy_provider: Arc::new(WindowsKuduAppPrivacy),
        kudu_privacy_shield_provider,
        kudu_firewall_audit_provider: Arc::new(WindowsKuduFirewallAudit),
        kudu_service_manager_provider: Arc::new(WindowsKuduServiceManager),
        kudu_recovery_provider,
        kudu_game_mode_provider,
        kudu_context_menu_provider: Arc::new(WindowsKuduContextMenuProvider::default()),
        kudu_registry_backup_provider,
        kudu_registry_cleaner_provider,
        kudu_startup_provider: Arc::new(WindowsKuduStartup),
        kudu_performance_monitor_provider: Arc::new(WindowsKuduPerformanceMonitor::default()),
        kudu_empty_folder_provider: Arc::new(WindowsKuduEmptyFolderCleaner::default()),
        kudu_large_file_provider: Arc::new(WindowsKuduLargeFileFinder::default()),
        kudu_disk_analyzer_provider: Arc::new(WindowsKuduDiskAnalyzer),
        kudu_debloater_provider: Arc::new(WindowsKuduDebloater),
        kudu_driver_manager_provider,
        kudu_driver_backup_root_error,
        kudu_disk_maintenance_provider: Arc::new(WindowsKuduDiskMaintenance::default()),
        kudu_disk_repair_provider: Arc::new(WindowsKuduDiskRepair::default()),
        kudu_history_provider: Arc::new(WindowsKuduHistory::default()),
        kudu_settings_provider,
        kudu_cloud_agent,
        kudu_breach_monitor_provider,
        kudu_schedule_store: schedule_store,
        kudu_schedule_runtime_provider,
        kudu_schedule_host_busy,
        kudu_schedule_host_generation,
        kudu_software_updater_provider: Arc::new(WindowsKuduSoftwareUpdater::default()),
        kudu_duplicate_provider: Arc::new(WindowsKuduDuplicateFinder::default()),
        kudu_storage_history_provider: Arc::new(WindowsKuduStorageHistory::default()),
        kudu_system_cleaner_provider: Arc::new(WindowsKuduSystemCleaner::default()),
        kudu_recycle_bin_provider: Arc::new(WindowsKuduRecycleBinProvider),
        kudu_system_managed_cleanup_provider: Arc::new(WindowsKuduSystemManagedCleanup),
        kudu_network_cleanup_provider: Arc::new(WindowsKuduNetworkCleanup::default()),
        kudu_leftovers_scanner,
        kudu_leftovers_cleaner,
        kudu_malware_action_provider,
        kudu_malware_scan_provider,
        duplicate_file_scanner: Arc::new(WindowsDuplicateFileScanner),
        invalid_shortcut_scanner: Arc::new(WindowsInvalidShortcutScanner),
        stale_uninstall_scanner: Arc::new(WindowsStaleUninstallScanner),
        context_menu_scanner: Arc::new(WindowsContextMenuScanner),
        context_menu_maintenance: Arc::new(WindowsContextMenuMaintenance),
        empty_directory_scanner,
        empty_directory_remover,
        component_store_cleanup_provider: Arc::new(WindowsComponentStoreCleanup),
        system_cleanup_provider: Arc::new(WindowsSystemCleanup),
        portable_migration_executor,
        defender_scanner,
        defender_management_provider: Arc::new(WindowsDefenderManagement),
        clamav_scanner,
        yara_scanner,
        yara_maintainer,
        definition_updater,
        combined_scanner,
        high_resource_process_scanner: Arc::new(WindowsHighResourceProcessScanner::default()),
        process_remediation_provider: Arc::new(WindowsProcessRemediationProvider),
        process_management_provider: Arc::new(WindowsProcessProvider),
        open_resource_searcher: Arc::new(WindowsOpenResourceSearcher),
        rootkit_audit: Arc::new(WindowsRootkitAudit),
        hosts_update_provider: Arc::new(WindowsHostsUpdater),
        software_update_provider: Arc::new(WindowsSoftwareUpdateProvider::default()),
        windows_activation_service: WindowsActivationService::new(Arc::new(WindowsActivation)),
        win11_upgrade_provider: Arc::new(WindowsWin11UpgradeCompatibility),
        win11_debloat_resources: WindowsWin11DebloatCatalog
            .load()
            .map_err(|error| error.to_string()),
        compute_sharing_provider: Arc::new(WindowsComputeSharing),
        scheduled_cleanup_task_provider: Arc::new(WindowsScheduledCleanupTaskManager),
    })
}

fn resolve_kudu_backup_root(settings: &dyn KuduSettingsProvider) -> Result<PathBuf, String> {
    let config = settings.read_config()?.unwrap_or(serde_json::Value::Null);
    if let Some(path) = config
        .get("settings")
        .and_then(|settings| settings.get("backupPath"))
        .and_then(serde_json::Value::as_str)
    {
        let configured = PathBuf::from(path);
        if !path.is_empty() && configured.is_absolute() {
            return Ok(configured);
        }
    }
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法读取当前用户目录，不能定位 Kudu 备份。".to_owned())?;
    Ok(profile.join("Documents").join("Kudu Backups"))
}

fn kudu_malware_scan_roots() -> Vec<app_core::malware_scan_core::MalwareScanRoot> {
    use app_core::malware_scan_core::MalwareScanRoot;

    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        })
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
    let env_path = |name: &str, fallback: PathBuf| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or(fallback)
    };
    let local_app_data = env_path("LOCALAPPDATA", profile.join(r"AppData\Local"));
    let app_data = env_path("APPDATA", profile.join(r"AppData\Roaming"));
    let program_data = env_path("ProgramData", PathBuf::from(r"C:\ProgramData"));
    let program_files = env_path("ProgramFiles", PathBuf::from(r"C:\Program Files"));
    let program_files_x86 = env_path(
        "ProgramFiles(x86)",
        PathBuf::from(r"C:\Program Files (x86)"),
    );
    [
        (profile.join("Downloads"), 6, 10_000),
        (profile.join("Desktop"), 4, 5_000),
        (profile.join("Documents"), 4, 5_000),
        (profile.clone(), 1, 500),
        (local_app_data.join("Temp"), 4, 10_000),
        (PathBuf::from(r"C:\Windows\Temp"), 3, 5_000),
        (PathBuf::from(r"C:\Users\Public"), 4, 3_000),
        (app_data, 5, 8_000),
        (local_app_data, 4, 8_000),
        (program_data, 3, 5_000),
        (program_files, 2, 3_000),
        (program_files_x86, 2, 3_000),
    ]
    .into_iter()
    .map(|(path, max_depth, max_files)| MalwareScanRoot {
        path: path.to_string_lossy().into_owned(),
        max_depth,
        max_files,
    })
    .collect()
}

fn ensure_administrator() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if unsafe { IsUserAnAdmin().as_bool() } {
        return true;
    }
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let path = executable
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let verb = "runas"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}
