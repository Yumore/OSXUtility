#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
#[path = "features/applications/app_group_ownership.rs"]
mod app_group_ownership;
#[cfg(windows)]
#[path = "features/cleanup/app_space.rs"]
mod app_space;
#[path = "features/packages/app_store.rs"]
mod app_store;
#[path = "features/applications/application_collections.rs"]
mod application_collections;
#[path = "features/applications/application_collections_ui.rs"]
mod application_collections_ui;
#[path = "features/applications/applications.rs"]
mod applications;
#[path = "features/agent/agent_catalog_ui.rs"]
mod agent_catalog_ui;
#[path = "features/agent/agent_extension_panels_ui.rs"]
mod agent_extension_panels_ui;
#[path = "features/agent/agent_pet_status_ui.rs"]
mod agent_pet_status_ui;
#[path = "features/agent/agent_chat_ui.rs"]
mod agent_chat_ui;
#[path = "features/agent/agent_remote_ui.rs"]
mod agent_remote_ui;
#[path = "features/agent/agent_resource_management_ui.rs"]
mod agent_resource_management_ui;
#[path = "features/agent/markdown_view.rs"]
mod agent_markdown_view;
#[path = "features/agent/image_preview.rs"]
mod agent_image_preview;
#[path = "features/agent/prompt_editor.rs"]
mod prompt_editor;
#[path = "features/agent/agent_settings_ui.rs"]
mod agent_settings_ui;
#[path = "features/applications/applications_ui.rs"]
mod applications_ui;
#[path = "features/archives/archives.rs"]
mod archives;
#[path = "features/archives/archives_ui.rs"]
mod archives_ui;
#[path = "features/android/android_help_ui.rs"]
mod android_help_ui;
#[cfg(not(windows))]
#[path = "features/android/android_adb_settings.rs"]
mod android_adb_settings;
#[path = "features/android/android_backup_panel.rs"]
mod android_backup_panel;
#[path = "features/android/android_cleanup_panel.rs"]
mod android_cleanup_panel;
#[path = "features/android/android_developer_shutdown_panel.rs"]
mod android_developer_shutdown_panel;
#[path = "features/android/android_device_panel.rs"]
mod android_device_panel;
#[cfg(windows)]
#[path = "features/android/android_platform_tools_panel.rs"]
mod android_platform_tools_panel;
#[cfg(windows)]
#[path = "features/android/android_usb_panel.rs"]
mod android_usb_panel;
#[path = "features/android/android_notification_panel.rs"]
mod android_notification_panel;
#[path = "features/android/android_quickapp_panel.rs"]
mod android_quickapp_panel;
#[path = "features/android/android_stay_awake_restore_panel.rs"]
mod android_stay_awake_restore_panel;
#[path = "features/cleanup/cleanup.rs"]
mod cleanup;
#[path = "features/cleanup/disk_scan_profile.rs"]
mod disk_scan_profile;
#[path = "features/cleanup/cleanup_ui.rs"]
mod cleanup_ui;
#[cfg(any(unix, windows))]
#[path = "features/cleanup/kudu_privacy_traces_panel.rs"]
mod kudu_privacy_traces_panel;
#[path = "features/cleanup/file_context_actions.rs"]
mod file_context_actions;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/stale_uninstall_panel.rs"]
mod stale_uninstall_panel;
#[cfg(windows)]
#[path = "features/cleanup/windows_clear_panel.rs"]
mod windows_clear_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/ccleaner_rule_estimate_panel.rs"]
mod ccleaner_rule_estimate_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/ccleaner_rule_execution_panel.rs"]
mod ccleaner_rule_execution_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/ccleaner_rule_manager_panel.rs"]
mod ccleaner_rule_manager_panel;
#[cfg(windows)]
#[path = "features/cleanup/ccleaner_rule_store_panel.rs"]
mod ccleaner_rule_store_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/ccleaner_space_usage_panel.rs"]
mod ccleaner_space_usage_panel;
#[cfg(windows)]
#[path = "features/cleanup/ccleaner_download_organizer_panel.rs"]
mod ccleaner_download_organizer_panel;
#[cfg(windows)]
#[path = "features/cleanup/ccleaner_softlink_panel.rs"]
mod ccleaner_softlink_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/ccleaner_cache_migration_panel.rs"]
mod ccleaner_cache_migration_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/just_clean_c_drive_panel.rs"]
mod just_clean_c_drive_panel;
#[cfg(windows)]
#[path = "features/cleanup/invalid_shortcuts.rs"]
mod invalid_shortcuts;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/kudu_leftovers_panel.rs"]
mod kudu_leftovers_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/network_cleanup.rs"]
mod network_cleanup;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/registry_cleaner.rs"]
mod registry_cleaner;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/storage/disk_analyzer.rs"]
mod disk_analyzer;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/storage/disk_maintenance.rs"]
mod disk_maintenance;
#[cfg(windows)]
#[path = "features/storage/kudu_disk_repair.rs"]
mod kudu_disk_repair;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/downloads_review.rs"]
mod downloads_review;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/kudu_history_share_card.rs"]
mod kudu_history_share_card;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/cleanup/kudu_history_share_panel.rs"]
mod kudu_history_share_panel;
#[path = "features/security/combined_scan_ui.rs"]
mod combined_scan_ui;
#[path = "features/security/community_signatures.rs"]
mod community_signatures;
#[path = "features/security/composite_audit.rs"]
mod composite_audit;
#[path = "features/security/defender.rs"]
mod defender;
#[path = "features/security/defender_ui.rs"]
mod defender_ui;
#[path = "features/security/definition_update_ui.rs"]
mod definition_update_ui;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/security/kudu_malware_quarantine_panel.rs"]
mod kudu_malware_quarantine_panel;
#[path = "features/downloads/download_notifications.rs"]
mod download_notifications;
#[path = "features/downloads/downloads.rs"]
mod downloads;
#[path = "features/downloads/downloads_ui.rs"]
mod downloads_ui;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/storage/file_shredder.rs"]
mod file_shredder;
#[cfg(target_os = "macos")]
#[path = "features/applications/homebrew_cask_updates.rs"]
mod homebrew_cask_updates;
#[cfg(target_os = "macos")]
#[path = "features/applications/app_store_updates.rs"]
mod app_store_updates;
#[cfg(any(unix, windows))]
#[path = "features/cleanup/kudu_cleanup_receipts.rs"]
mod kudu_cleanup_receipts;
#[cfg(target_os = "macos")]
#[path = "features/applications/macos_app_uninstall.rs"]
mod macos_app_uninstall;
#[cfg(target_os = "macos")]
#[path = "features/applications/finder_uninstall.rs"]
mod finder_uninstall;
#[cfg(target_os = "macos")]
#[path = "features/applications/macos_app_uninstall_ui.rs"]
mod macos_app_uninstall_ui;
#[cfg(target_os = "macos")]
#[path = "features/cleanup/macos_cache.rs"]
mod macos_cache;
#[cfg(target_os = "macos")]
#[path = "features/cleanup/mole.rs"]
mod mole;
#[cfg(windows)]
#[path = "features/automation/scheduled_cleanup_ui.rs"]
mod scheduled_cleanup_ui;
#[cfg(windows)]
#[path = "features/platform/legacy_ccleaner_config_migration_ui.rs"]
mod legacy_ccleaner_config_migration_ui;
#[cfg(any(windows, unix))]
#[path = "features/automation/kudu_schedules_panel.rs"]
mod kudu_schedules_panel;
#[cfg(windows)]
#[path = "features/automation/kudu_schedule_runner.rs"]
mod kudu_schedule_runner;
#[cfg(unix)]
#[path = "features/automation/posix_kudu_schedule_runner.rs"]
mod posix_kudu_schedule_runner;
#[cfg(unix)]
#[path = "features/cleanup/posix_system_cleanup_panel.rs"]
mod posix_system_cleanup_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_context_menu_panel.rs"]
mod kudu_context_menu_panel;
#[cfg_attr(not(any(windows, unix)), allow(dead_code))]
#[path = "features/system/kudu_settings_panel.rs"]
mod kudu_settings_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/association_restore_panel.rs"]
mod association_restore_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_about_panel.rs"]
mod kudu_about_panel;
#[path = "features/system/about_panel.rs"]
mod about_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/automation/kudu_game_mode_panel.rs"]
mod kudu_game_mode_panel;
#[cfg(target_os = "macos")]
#[path = "features/applications/sparkle_installer.rs"]
mod sparkle_installer;
#[cfg(target_os = "macos")]
#[path = "features/applications/sparkle_updates.rs"]
mod sparkle_updates;
#[path = "features/applications/osxutility_update.rs"]
mod osxutility_update;
#[cfg(target_os = "macos")]
#[path = "features/applications/osxutility_update_worker.rs"]
mod osxutility_update_worker;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/storage/storage_history.rs"]
mod storage_history;
#[cfg(target_os = "macos")]
#[path = "features/applications/uninstall_history.rs"]
mod uninstall_history;
#[cfg(windows)]
#[path = "features/system/windows_activation_adapter.rs"]
mod windows_activation_adapter;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/windows_activation_panel.rs"]
mod windows_activation_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/windows_activation_result.rs"]
mod windows_activation_result;
#[cfg(windows)]
#[path = "features/applications/windows_uninstaller.rs"]
mod windows_uninstaller;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_service_manager_panel.rs"]
mod kudu_service_manager_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_recovery_panel.rs"]
mod kudu_recovery_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_driver_manager_panel.rs"]
mod kudu_driver_manager_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/kudu_debloater_panel.rs"]
mod kudu_debloater_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/win11_debloat_panel.rs"]
mod win11_debloat_panel;
#[cfg(windows)]
#[path = "features/system/win11_upgrade_compatibility_panel.rs"]
mod win11_upgrade_compatibility_panel;
#[cfg(windows)]
#[path = "features/system/compute_sharing.rs"]
mod compute_sharing;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/system/user_data_migration.rs"]
mod user_data_migration_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/applications/software_move.rs"]
mod software_move_panel;
#[path = "features/archives/zstd_reader.rs"]
mod zstd_reader;
pub(crate) use app_core::kudu_engine_preferences as engine_preferences;
#[path = "features/security/engine_settings_ui.rs"]
mod engine_settings_ui;
#[path = "features/packages/homebrew.rs"]
mod homebrew;
#[path = "features/network/hosts.rs"]
mod hosts;
#[path = "features/network/hosts_ui.rs"]
mod hosts_ui;
#[path = "features/security/launch_items.rs"]
mod launch_items;
#[cfg(unix)]
#[path = "features/security/posix_persistence_audit_scan.rs"]
mod posix_persistence_audit_scan;
#[cfg(unix)]
#[path = "features/security/posix_kudu_malware_scanner.rs"]
mod posix_kudu_malware_scanner;
#[cfg(unix)]
#[path = "features/security/posix_kudu_yara.rs"]
mod posix_kudu_yara;
#[cfg(unix)]
#[path = "features/security/posix_yara_scanner.rs"]
mod posix_yara_scanner;
#[path = "features/packages/linux_operations.rs"]
mod linux_operations;
#[path = "features/packages/linux_packages.rs"]
mod linux_packages;
#[path = "features/packages/linux_search.rs"]
mod linux_search;
#[path = "features/security/machunt_audit.rs"]
mod machunt_audit;
#[cfg(target_os = "macos")]
#[path = "features/security/macos_firewall_panel.rs"]
mod macos_firewall_panel;
#[cfg(target_os = "macos")]
#[path = "features/platform/macos_navigation.rs"]
mod macos_navigation;
#[cfg(target_os = "macos")]
#[path = "features/platform/macos_window.rs"]
mod macos_window;
#[path = "features/cleanup/macos_orphans.rs"]
mod macos_orphans;
#[path = "features/packages/macports.rs"]
mod macports;
#[path = "features/packages/macports_install_queue.rs"]
mod macports_install_queue;
#[cfg(target_os = "macos")]
#[path = "features/packages/macports_credentials.rs"]
mod macports_credentials;
#[cfg(target_os = "macos")]
#[path = "features/packages/macports_credentials_panel.rs"]
mod macports_credentials_panel;
#[path = "features/packages/macports_source.rs"]
mod macports_source;
#[path = "features/security/malware_markers.rs"]
mod malware_markers;
#[path = "features/automation/memory_automation.rs"]
mod memory_automation;
#[path = "features/automation/activity_task_handle.rs"]
mod activity_task_handle;
#[path = "features/automation/activity_task_center.rs"]
mod activity_task_center;
#[path = "features/automation/activity_task_reporter.rs"]
mod activity_task_reporter;
#[path = "features/automation/activity_task_snapshot.rs"]
mod activity_task_snapshot;
#[path = "features/automation/memory_automation_ui.rs"]
mod memory_automation_ui;
#[path = "features/automation/activity_ui.rs"]
mod activity_ui;
#[cfg(target_os = "macos")]
#[path = "features/monitoring/menu_bar_agent.rs"]
mod menu_bar_agent;
#[cfg(target_os = "macos")]
#[path = "features/monitoring/menu_bar_settings.rs"]
mod menu_bar_settings;
#[cfg(target_os = "macos")]
#[path = "features/monitoring/menu_bar_tray.rs"]
mod menu_bar_tray;
#[cfg(target_os = "macos")]
#[path = "features/monitoring/desktop_overlay_macos.rs"]
mod desktop_overlay_macos;
#[path = "features/monitoring/monitoring.rs"]
mod monitoring;
#[path = "features/monitoring/kudu_performance_diagnostics_cipher.rs"]
mod kudu_performance_diagnostics_cipher;
#[path = "features/monitoring/kudu_performance_diagnostics_cloud.rs"]
mod kudu_performance_diagnostics_cloud;
#[path = "features/monitoring/kudu_performance_diagnostics_sampler.rs"]
mod kudu_performance_diagnostics_sampler;
#[path = "features/monitoring/kudu_performance_diagnostics_runtime.rs"]
mod kudu_performance_diagnostics_runtime;
#[path = "features/monitoring/desktop_overlay.rs"]
mod desktop_overlay;
#[path = "features/monitoring/monitoring_ui.rs"]
mod monitoring_ui;
#[cfg(any(windows, unix))]
#[path = "features/monitoring/kudu_performance_diagnostics_panel.rs"]
mod kudu_performance_diagnostics_panel;
#[cfg(windows)]
#[path = "features/monitoring/windows_kudu_performance_panel.rs"]
mod windows_kudu_performance_panel;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/monitoring/high_resource_process_ui.rs"]
mod high_resource_process_ui;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/monitoring/process_management_ui.rs"]
mod process_management_ui;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/monitoring/system_audit_panel.rs"]
mod system_audit_panel;
#[path = "features/security/network_processes.rs"]
mod network_processes;
#[path = "features/platform/overview_ui.rs"]
mod overview_ui;
#[path = "features/platform/kudu_dashboard_counts.rs"]
mod kudu_dashboard_counts;
#[path = "features/packages/packages_ui.rs"]
mod packages_ui;
#[path = "features/packages/repo_store.rs"]
mod repo_store;
#[path = "features/security/permission_audit.rs"]
mod permission_audit;
#[path = "features/platform/platform.rs"]
mod platform;
#[path = "features/platform/onboarding.rs"]
mod onboarding;
#[path = "features/platform/process_memory_trim.rs"]
mod process_memory_trim;
#[path = "features/platform/cjk_font.rs"]
mod cjk_font;
#[path = "features/platform/language.rs"]
mod language;
#[path = "features/platform/cleaner_language_pack.rs"]
mod cleaner_language_pack;
#[path = "features/platform/theme_choice.rs"]
mod theme_choice;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[path = "features/platform/application_tray.rs"]
mod application_tray;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[path = "features/platform/application_tray_action.rs"]
mod application_tray_action;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[path = "features/platform/tray_event_dispatcher.rs"]
mod tray_event_dispatcher;
#[cfg(target_os = "macos")]
#[path = "features/platform/operation_log.rs"]
mod operation_log;
#[path = "features/platform/user_preferences.rs"]
mod user_preferences;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[allow(dead_code)]
#[path = "features/platform/legacy_cleaner_preferences.rs"]
mod legacy_cleaner_preferences;
#[path = "features/security/process_visibility.rs"]
mod process_visibility;
#[path = "features/security/rootkit_ui.rs"]
mod rootkit_ui;
#[path = "features/screenshots/screenshots.rs"]
mod screenshots;
#[path = "features/screenshots/annotations.rs"]
mod screenshots_annotations;
#[path = "features/screenshots/ocr.rs"]
mod screenshots_ocr;
#[path = "features/screenshots/screenshots_ui.rs"]
mod screenshots_ui;
#[path = "features/security/security.rs"]
mod security;
#[path = "features/security/security_ui.rs"]
mod security_ui;
#[cfg(target_os = "macos")]
#[path = "features/monitoring/service_management.rs"]
mod service_management;
#[path = "features/security/signature_update.rs"]
mod signature_update;
#[path = "features/automation/startup.rs"]
mod startup;
#[path = "features/automation/startup_macos.rs"]
mod startup_macos;
#[path = "features/automation/startup_ui.rs"]
mod startup_ui;
#[path = "features/security/windows_cve_scanner.rs"]
mod windows_cve_scanner;
#[cfg(windows)]
#[path = "features/security/windows_cve_scanner_provider.rs"]
mod windows_cve_scanner_provider;
#[path = "features/security/windows_app_privacy_panel.rs"]
mod windows_app_privacy_panel;
#[path = "features/security/windows_privacy_settings_panel.rs"]
mod windows_privacy_settings_panel;
#[cfg(windows)]
#[path = "features/security/windows_kudu_cloud_panel.rs"]
mod windows_kudu_cloud_panel;
#[cfg(windows)]
#[path = "features/security/windows_kudu_threat_monitor_panel.rs"]
mod windows_kudu_threat_monitor_panel;
#[cfg(windows)]
#[path = "features/security/windows_kudu_breach_monitor_panel.rs"]
mod windows_kudu_breach_monitor_panel;
#[path = "features/security/windows_firewall_audit.rs"]
mod windows_firewall_audit;
#[path = "features/packages/windows_updates.rs"]
mod windows_updates;
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "features/packages/software_updater.rs"]
mod software_updater;
#[path = "features/security/yara_ui.rs"]
mod yara_ui;

use app_core::hosts_update::HostsUpdatePreview;
use app_core::kudu_startup::{StartupBootTrace, StartupItem, StartupScanReport, StartupSource};
use app_material::{palette, ThemeMode};
use applications::InstalledApp;
use eframe::egui;
#[cfg(not(target_os = "macos"))]
use eframe::egui::{Color32, RichText};
use homebrew::{BatchUninstall, BatchUpgrade, BrewPackage, Operation as BrewOperation};
use macports::{Inventory, Port, PortBatchUpgrade, PortOperation, SearchResult};
use platform::Platform;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use zeroize::Zeroize;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    About,
    Preferences,
    Activity,
    Agent,
    AndroidHelp,
    AndroidDevices,
    Applications,
    Packages,
    Security,
    Cleanup,
    Monitoring,
    #[cfg(any(windows, unix))]
    KuduPerformanceDiagnostics,
    #[cfg(windows)]
    ComputeSharing,
    #[cfg(windows)]
    UserDataMigration,
    #[cfg(windows)]
    SoftwareMove,
    #[cfg(windows)]
    ProcessManagement,
    Automation,
    Startup,
    Hosts,
    Archives,
    Downloads,
    Screenshots,
    #[cfg(windows)]
    WindowsUninstaller,
    #[cfg(windows)]
    WindowsContextMenu,
    #[cfg(windows)]
    WindowsKuduSettings,
    #[cfg(unix)]
    PosixKuduSettings,
    #[cfg(windows)]
    WindowsAssociationRestore,
    #[cfg(windows)]
    KuduAbout,
    #[cfg(windows)]
    WindowsActivation,
    #[cfg(windows)]
    WindowsServiceManager,
    #[cfg(windows)]
    WindowsRecovery,
    #[cfg(windows)]
    WindowsDriverManager,
    #[cfg(windows)]
    WindowsDebloater,
    #[cfg(windows)]
    WindowsWin11Debloat,
    #[cfg(windows)]
    WindowsWin11UpgradeCompatibility,
}

#[derive(Clone, Copy, PartialEq)]
enum PackageTab {
    Installed,
    Search,
}

#[derive(Clone, Copy, PartialEq)]
enum WindowsPackageView {
    PackageManager,
    SoftwareUpdates,
}

#[derive(Clone, Copy, PartialEq)]
enum PackageSource {
    MacPorts,
    Homebrew,
    AppStore,
    RepoStore,
}

struct UnifiedApp {
    #[cfg(target_os = "macos")]
    macos_navigation: macos_navigation::MacosNavigation,
    platform: Platform,
    theme: ThemeMode,
    preferences: user_preferences::UserPreferences,
    first_run_onboarding: onboarding::Onboarding,
    pending_onboarding_autostart: Option<Receiver<Result<(), String>>>,
    #[cfg(windows)]
    pending_legacy_kudu_autostart: Option<Receiver<Result<(), String>>>,
    pending_cleaner_language_pack: Option<Receiver<cleaner_language_pack::TranslationPackEvent>>,
    cleaner_language_pack_started: bool,
    preferences_error: Option<String>,
    migration_save_warning: Option<String>,
    page: Page,
    agent_catalog_panel: agent_catalog_ui::AgentCatalogPanel,
    overview_mode: overview_ui::OverviewMode,
    windows_system_audit_panel: Option<system_audit_panel::SystemAuditPanel>,
    dashboard_counts: Option<kudu_dashboard_counts::DashboardCounts>,
    pending_dashboard_counts: Option<Receiver<kudu_dashboard_counts::DashboardCounts>>,
    search: String,
    applications: Vec<InstalledApp>,
    osxutility_update_panel: osxutility_update::OSXUtilityUpdatePanel,
    application_scan_skipped: usize,
    application_collections_panel: application_collections_ui::ApplicationCollectionsPanel,
    android_device_panel: android_device_panel::AndroidDevicePanel,
    pending_scan: Option<Receiver<applications::ScanReport>>,
    #[cfg(target_os = "macos")]
    sparkle_check_report: Option<sparkle_updates::SparkleCheckReport>,
    #[cfg(target_os = "macos")]
    pending_sparkle_check: Option<Receiver<sparkle_updates::SparkleCheckReport>>,
    #[cfg(target_os = "macos")]
    sparkle_check_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    #[cfg(target_os = "macos")]
    sparkle_check_activity_language: Option<language::Language>,
    #[cfg(target_os = "macos")]
    homebrew_cask_update_report: Option<homebrew_cask_updates::CaskUpdateReport>,
    #[cfg(target_os = "macos")]
    pending_homebrew_cask_update: Option<Receiver<homebrew_cask_updates::CaskUpdateReport>>,
    #[cfg(target_os = "macos")]
    homebrew_cask_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    #[cfg(target_os = "macos")]
    homebrew_cask_activity_language: Option<language::Language>,
    #[cfg(target_os = "macos")]
    app_store_update_report: Option<app_store_updates::AppStoreCheckReport>,
    #[cfg(target_os = "macos")]
    pending_app_store_update: Option<Receiver<app_store_updates::AppStoreCheckReport>>,
    #[cfg(target_os = "macos")]
    pending_sparkle_install: Option<Receiver<sparkle_installer::InstallEvent>>,
    #[cfg(target_os = "macos")]
    sparkle_install_path: Option<String>,
    #[cfg(target_os = "macos")]
    sparkle_install_progress: Option<u8>,
    #[cfg(target_os = "macos")]
    sparkle_install_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    #[cfg(target_os = "macos")]
    sparkle_install_activity_stage: Option<String>,
    #[cfg(target_os = "macos")]
    sparkle_install_message: Option<String>,
    #[cfg(target_os = "macos")]
    sparkle_install_logs: Vec<String>,
    #[cfg(target_os = "macos")]
    sparkle_install_error: Option<String>,
    #[cfg(target_os = "macos")]
    pending_sparkle_recovery: Option<Receiver<Vec<String>>>,
    #[cfg(target_os = "macos")]
    sparkle_recovery_messages: Vec<String>,
    #[cfg(target_os = "macos")]
    show_uninstall_history: bool,
    #[cfg(target_os = "macos")]
    uninstall_history_panel: uninstall_history::UninstallHistoryPanel,
    #[cfg(target_os = "macos")]
    show_mac_app_uninstall: bool,
    #[cfg(target_os = "macos")]
    mac_app_uninstall_panel: macos_app_uninstall_ui::MacApplicationUninstallPanel,
    package_search: String,
    package_source: PackageSource,
    app_store_query: String,
    app_store_tab: PackageTab,
    mas_inventory: Option<app_store::StoreInventory>,
    mas_loaded: bool,
    mas_error: Option<String>,
    pending_mas: Option<Receiver<Result<app_store::StoreInventory, String>>>,
    confirm_mas_operation: Option<app_store::MasOperation>,
    running_mas_operation: Option<app_store::MasOperation>,
    pending_mas_operation: Option<Receiver<Result<String, String>>>,
    mas_notice: Option<Result<String, String>>,
    app_store_results: Vec<app_store::StoreResult>,
    app_store_error: Option<String>,
    app_store_searched: bool,
    pending_app_store: Option<Receiver<Result<Vec<app_store::StoreResult>, String>>>,
    #[cfg(target_os = "macos")]
    repo_store_query: String,
    #[cfg(target_os = "macos")]
    repo_store_results: Vec<repo_store::RepositoryResult>,
    #[cfg(target_os = "macos")]
    repo_store_error: Option<String>,
    #[cfg(target_os = "macos")]
    repo_store_searched: bool,
    #[cfg(target_os = "macos")]
    pending_repo_store_search: Option<Receiver<Result<Vec<repo_store::RepositoryResult>, String>>>,
    #[cfg(target_os = "macos")]
    pending_repo_store_prepare: Option<Receiver<Result<repo_store::InstallPlan, String>>>,
    #[cfg(target_os = "macos")]
    repo_store_candidate: Option<repo_store::InstallPlan>,
    #[cfg(target_os = "macos")]
    repo_store_review_open: bool,
    #[cfg(target_os = "macos")]
    repo_store_notice: Option<Result<String, String>>,
    #[cfg(target_os = "macos")]
    pending_repo_store_install: Option<Receiver<repo_store::InstallEvent>>,
    #[cfg(target_os = "macos")]
    repo_store_install_cancel: Option<archives::CancellationToken>,
    #[cfg(target_os = "macos")]
    repo_store_install_task: Option<activity_task_reporter::ActivityTaskReporter>,
    #[cfg(target_os = "macos")]
    repo_store_install_progress: Option<(String, Option<u64>, Option<u64>, String)>,
    #[cfg(target_os = "macos")]
    repo_store_install_logs: Vec<String>,
    #[cfg(target_os = "macos")]
    macports_credentials_panel: macports_credentials_panel::MacPortsCredentialsPanel,
    package_tab: PackageTab,
    catalog_query: String,
    catalog_results: Vec<SearchResult>,
    catalog_error: Option<String>,
    pending_catalog: Option<Receiver<Result<Vec<SearchResult>, String>>>,
    ports: Vec<Port>,
    ports_loaded: bool,
    ports_error: Option<String>,
    update_error: Option<String>,
    pending_ports: Option<Receiver<Result<Inventory, String>>>,
    confirm_operation: Option<PortOperation>,
    running_operation: Option<PortOperation>,
    pending_operation: Option<Receiver<Result<String, String>>>,
    install_queue: Vec<String>,
    install_queue_notice: Option<String>,
    install_queue_error: Option<String>,
    confirm_install_queue: bool,
    running_install_queue: bool,
    confirm_port_batch: Option<PortBatchUpgrade>,
    running_port_batch: Option<PortBatchUpgrade>,
    pending_port_batch: Option<Receiver<Result<String, String>>>,
    confirm_port_selfupdate: bool,
    pending_port_selfupdate: Option<Receiver<Result<String, String>>>,
    show_port_source: bool,
    port_source_loaded: bool,
    port_source: Option<macports_source::SourceState>,
    port_source_input: String,
    port_source_preview: Option<macports_source::SourcePreview>,
    port_source_error: Option<String>,
    port_source_notice: Option<Result<String, String>>,
    pending_port_source: Option<Receiver<Result<macports_source::SourceState, String>>>,
    pending_port_source_apply: Option<Receiver<Result<String, String>>>,
    confirm_port_source_apply: bool,
    operation_notice: Option<Result<String, String>>,
    brew_packages: Vec<BrewPackage>,
    brew_selected_packages: BTreeSet<(homebrew::PackageKind, String)>,
    brew_remove_cask_leftovers: bool,
    brew_loaded: bool,
    brew_filter: String,
    brew_tab: PackageTab,
    brew_query: String,
    brew_searched: bool,
    brew_results: Vec<homebrew::SearchResult>,
    brew_search_error: Option<String>,
    pending_brew_search: Option<Receiver<Result<Vec<homebrew::SearchResult>, String>>>,
    brew_error: Option<String>,
    pending_brew: Option<Receiver<Result<Vec<BrewPackage>, String>>>,
    pending_brew_prepare: Option<Receiver<Result<std::path::PathBuf, String>>>,
    confirm_brew_operation: Option<BrewOperation>,
    running_brew_operation: Option<BrewOperation>,
    pending_brew_operation: Option<Receiver<Result<String, String>>>,
    brew_operation_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    brew_operation_activity_language: Option<language::Language>,
    confirm_brew_batch: Option<BatchUpgrade>,
    running_brew_batch: Option<BatchUpgrade>,
    pending_brew_batch: Option<Receiver<Result<String, String>>>,
    confirm_brew_uninstall: Option<BatchUninstall>,
    running_brew_uninstall: Option<BatchUninstall>,
    pending_brew_uninstall: Option<Receiver<Result<String, String>>>,
    confirm_brew_update: bool,
    pending_brew_update: Option<Receiver<Result<String, String>>>,
    pending_brew_output: Option<Receiver<String>>,
    brew_update_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    brew_update_activity_language: Option<language::Language>,
    brew_notice: Option<Result<String, String>>,
    linux_inventory: Option<linux_packages::Inventory>,
    linux_filter: String,
    linux_tab: PackageTab,
    linux_query: String,
    linux_results: Vec<linux_search::SearchResult>,
    linux_search_error: Option<String>,
    linux_searched: bool,
    pending_linux_search: Option<Receiver<Result<Vec<linux_search::SearchResult>, String>>>,
    linux_loaded: bool,
    linux_error: Option<String>,
    pending_linux_packages: Option<Receiver<Result<linux_packages::Inventory, String>>>,
    confirm_linux_operation: Option<linux_operations::Operation>,
    running_linux_operation: Option<linux_operations::Operation>,
    pending_linux_operation: Option<Receiver<Result<String, String>>>,
    linux_operation_notice: Option<Result<String, String>>,
    windows_updates: Option<app_core::kudu_software_updater::SoftwareUpdateCheckResult>,
    windows_package_view: WindowsPackageView,
    windows_software_updater_panel: Option<software_updater::SoftwareUpdaterPanel>,
    #[cfg_attr(not(windows), allow(dead_code))]
    windows_software_update_history_receiver: Option<Receiver<Result<(), String>>>,
    windows_software_update_history_error: Option<String>,
    windows_updates_loaded: bool,
    confirm_windows_scan: bool,
    windows_filter: String,
    windows_updates_error: Option<String>,
    pending_windows_updates: Option<
        Receiver<Result<app_core::kudu_software_updater::SoftwareUpdateCheckResult, String>>,
    >,
    windows_install_id: String,
    windows_install_manager: app_core::kudu_software_updater::SoftwarePackageManager,
    confirm_windows_update: Option<app_core::kudu_software_updater::SoftwareUpdateRequestItem>,
    running_windows_update: Option<app_core::kudu_software_updater::SoftwareUpdateRequestItem>,
    pending_windows_update: Option<Receiver<Result<String, String>>>,
    confirm_windows_package_action: Option<(
        windows_updates::PackageAction,
        app_core::kudu_software_updater::SoftwareUpdateRequestItem,
    )>,
    running_windows_package_action: Option<(
        windows_updates::PackageAction,
        app_core::kudu_software_updater::SoftwareUpdateRequestItem,
    )>,
    pending_windows_package_action: Option<Receiver<Result<String, String>>>,
    windows_update_notice: Option<Result<String, String>>,
    windows_firewall_audit_panel: Option<windows_firewall_audit::KuduFirewallAuditPanel>,
    windows_cve_scanner_panel: Option<windows_cve_scanner::KuduCveScannerPanel>,
    windows_app_privacy_panel: Option<windows_app_privacy_panel::WindowsAppPrivacyPanel>,
    windows_privacy_settings_panel:
        Option<windows_privacy_settings_panel::WindowsPrivacySettingsPanel>,
    #[cfg(windows)]
    windows_kudu_cloud_agent: std::sync::Arc<app_platform_windows::WindowsKuduCloudAgent>,
    #[cfg(windows)]
    windows_kudu_cloud_panel: windows_kudu_cloud_panel::WindowsKuduCloudPanel,
    #[cfg(windows)]
    windows_kudu_threat_monitor_panel:
        windows_kudu_threat_monitor_panel::WindowsKuduThreatMonitorPanel,
    #[cfg(windows)]
    windows_kudu_breach_monitor_panel:
        windows_kudu_breach_monitor_panel::WindowsKuduBreachMonitorPanel,
    #[cfg(windows)]
    kudu_malware_quarantine_panel:
        Option<kudu_malware_quarantine_panel::KuduMalwareQuarantinePanel>,
    #[cfg(windows)]
    kudu_malware_quarantine_error: Option<String>,
    #[cfg(unix)]
    posix_kudu_malware_panel: kudu_malware_quarantine_panel::KuduMalwareQuarantinePanel,
    #[cfg(windows)]
    windows_uninstaller_panel: windows_uninstaller::KuduUninstallerPanel,
    #[cfg(windows)]
    kudu_context_menu_panel: kudu_context_menu_panel::KuduContextMenuPanel,
    #[cfg(any(windows, unix))]
    kudu_settings_panel: kudu_settings_panel::KuduSettingsPanel,
    #[cfg(windows)]
    windows_association_restore_panel: association_restore_panel::AssociationRestorePanel,
    #[cfg(windows)]
    windows_activation_panel: windows_activation_panel::WindowsActivationPanel,
    #[cfg(windows)]
    kudu_service_manager_panel: kudu_service_manager_panel::KuduServiceManagerPanel,
    #[cfg(windows)]
    kudu_recovery_panel: kudu_recovery_panel::KuduRecoveryPanel,
    #[cfg(windows)]
    kudu_driver_manager_panel: kudu_driver_manager_panel::KuduDriverManagerPanel,
    #[cfg(windows)]
    kudu_debloater_panel: kudu_debloater_panel::KuduDebloaterPanel,
    #[cfg(windows)]
    win11_debloat_panel: win11_debloat_panel::Win11DebloatPanel,
    #[cfg(windows)]
    win11_upgrade_compatibility_panel:
        win11_upgrade_compatibility_panel::Win11UpgradeCompatibilityPanel,
    #[cfg(windows)]
    compute_sharing_panel: compute_sharing::ComputeSharingPanel,
    #[cfg(windows)]
    user_data_migration_panel: user_data_migration_panel::UserDataMigrationPanel,
    #[cfg(windows)]
    software_move_panel: software_move_panel::SoftwareMovePanel,
    scan_path: String,
    cleanup_path: String,
    duplicate_scan_roots: Vec<std::path::PathBuf>,
    cleanup_tab: cleanup_ui::CleanupTab,
    cleanup_path_action_notice: Option<Result<(), String>>,
    #[cfg(windows)]
    stale_uninstall_panel: stale_uninstall_panel::StaleUninstallPanel,
    #[cfg(windows)]
    full_disk_large_files_panel: cleanup_ui::FullDiskLargeFilesPanel,
    #[cfg(windows)]
    app_space: app_space::AppSpacePanel,
    #[cfg(any(unix, windows))]
    kudu_privacy_traces_panel: kudu_privacy_traces_panel::KuduPrivacyTracesPanel,
    #[cfg(windows)]
    windows_clear_panel: windows_clear_panel::WindowsClearPanel,
    #[cfg(windows)]
    ccleaner_rule_estimate_panel: ccleaner_rule_estimate_panel::CcleanerRuleEstimatePanel,
    #[cfg(windows)]
    ccleaner_rule_manager_panel: ccleaner_rule_manager_panel::CcleanerRuleManagerPanel,
    #[cfg(windows)]
    ccleaner_rule_execution_panel: ccleaner_rule_execution_panel::CcleanerRuleExecutionPanel,
    #[cfg(windows)]
    ccleaner_rule_estimate_tab_active: bool,
    #[cfg(windows)]
    ccleaner_rule_store_panel: ccleaner_rule_store_panel::CcleanerRuleStorePanel,
    #[cfg(windows)]
    ccleaner_rule_store_tab_active: bool,
    #[cfg(windows)]
    ccleaner_config_directory_error: Option<String>,
    #[cfg(windows)]
    ccleaner_config_directory_changed: bool,
    #[cfg(windows)]
    ccleaner_config_directory_locator_update_failed: bool,
    #[cfg(windows)]
    ccleaner_config_directory_read_failed: bool,
    #[cfg(windows)]
    legacy_ccleaner_config_migration_panel:
        legacy_ccleaner_config_migration_ui::LegacyCcleanerConfigMigrationPanel,
    #[cfg(windows)]
    ccleaner_space_usage_panel: ccleaner_space_usage_panel::CCleanerSpaceUsagePanel,
    #[cfg(windows)]
    ccleaner_space_usage_tab_active: bool,
    #[cfg(windows)]
    ccleaner_download_organizer_panel:
        ccleaner_download_organizer_panel::CCleanerDownloadOrganizerPanel,
    #[cfg(windows)]
    ccleaner_download_organizer_tab_active: bool,
    #[cfg(windows)]
    ccleaner_softlink_panel: ccleaner_softlink_panel::CcleanerSoftlinkPanel,
    #[cfg(windows)]
    ccleaner_softlink_tab_active: bool,
    #[cfg(windows)]
    ccleaner_cache_migration_panel:
        ccleaner_cache_migration_panel::CcleanerCacheMigrationPanel,
    #[cfg(windows)]
    just_clean_c_drive_panel: just_clean_c_drive_panel::JustCleanCDrivePanel,
    #[cfg(windows)]
    just_clean_c_drive_tab_active: bool,
    #[cfg(windows)]
    kudu_leftovers_panel: kudu_leftovers_panel::KuduLeftoversPanel,
    #[cfg(windows)]
    kudu_leftovers_tab_active: bool,
    #[cfg(any(unix, windows))]
    kudu_cleanup_receipts: kudu_cleanup_receipts::KuduCleanupReceiptsPanel,
    #[cfg(unix)]
    posix_system_cleanup_panel: posix_system_cleanup_panel::PosixSystemCleanupPanel,
    #[cfg(windows)]
    kudu_invalid_shortcuts_panel: invalid_shortcuts::KuduInvalidShortcutsPanel,
    #[cfg(windows)]
    kudu_network_cleanup_panel: network_cleanup::KuduNetworkCleanupPanel,
    #[cfg(windows)]
    kudu_registry_cleaner_panel: registry_cleaner::KuduRegistryCleanerPanel,
    #[cfg(windows)]
    kudu_disk_analyzer_panel: disk_analyzer::KuduDiskAnalyzerPanel,
    #[cfg(windows)]
    kudu_disk_maintenance_panel: disk_maintenance::KuduDiskMaintenancePanel,
    #[cfg(windows)]
    kudu_disk_repair_panel: kudu_disk_repair::KuduDiskRepairPanel,
    #[cfg(any(unix, windows))]
    kudu_storage_history_panel: storage_history::KuduStorageHistoryPanel,
    #[cfg(windows)]
    kudu_file_shredder_panel: file_shredder::KuduFileShredderPanel,
    #[cfg(windows)]
    kudu_downloads_review_panel: downloads_review::KuduDownloadsReviewPanel,
    #[cfg(any(unix, windows))]
    kudu_history_share_panel: kudu_history_share_panel::KuduHistorySharePanel,
    #[cfg(windows)]
    scheduled_cleanup_panel: scheduled_cleanup_ui::ScheduledCleanupPanel,
    #[cfg(any(windows, unix))]
    kudu_schedules_panel: kudu_schedules_panel::KuduSchedulesPanel,
    #[cfg(windows)]
    kudu_schedule_runner: kudu_schedule_runner::KuduScheduleRunner,
    #[cfg(windows)]
    kudu_schedule_runtime: std::sync::Arc<app_platform_windows::WindowsKuduScheduleRuntimeProvider>,
    #[cfg(unix)]
    posix_kudu_schedule_runner: posix_kudu_schedule_runner::PosixKuduScheduleRunner,
    #[cfg(unix)]
    posix_kudu_schedule_runtime:
        std::sync::Arc<app_platform_posix::PosixKuduScheduleRuntimeProvider>,
    #[cfg(any(windows, unix))]
    kudu_schedule_host_busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(any(windows, unix))]
    kudu_schedule_host_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    #[cfg(windows)]
    kudu_game_mode_panel: kudu_game_mode_panel::KuduGameModePanel,
    #[cfg(target_os = "macos")]
    macos_cache_panel: macos_cache::MacOsCachePanel,
    skip_optional_large_files: bool,
    cleanup_minimum_mb: String,
    cleanup_report: Option<cleanup::LargeFileReport>,
    cleanup_error: Option<String>,
    pending_cleanup_scan:
        Option<Receiver<Result<cleanup::LargeFileReport, cleanup::LargeFileScanError>>>,
    large_file_scan_progress: Option<Receiver<cleanup::LargeFileScanProgress>>,
    large_file_scan_cancel: Option<archives::CancellationToken>,
    large_file_activity: Option<activity_task_reporter::ActivityTaskReporter>,
    large_file_disk_profile: Option<disk_scan_profile::DiskScanProfile>,
    pending_large_file_profile_refresh: Option<(
        String,
        Receiver<Result<disk_scan_profile::DiskScanProfile, String>>,
    )>,
    large_file_profile_error: Option<String>,
    confirm_large_file_trash: Option<cleanup::LargeFile>,
    pending_large_file_trash: Option<Receiver<Result<String, String>>>,
    pending_cleanup_action_context: Option<(String, String)>,
    large_file_trash_notice: Option<Result<String, String>>,
    duplicate_minimum_mb: String,
    duplicate_report: Option<cleanup::DuplicateReport>,
    duplicate_error: Option<String>,
    pending_duplicate_scan:
        Option<Receiver<Result<cleanup::DuplicateReport, cleanup::DuplicateScanError>>>,
    duplicate_scan_progress: Option<Receiver<cleanup::DuplicateScanProgress>>,
    duplicate_scan_cancel: Option<archives::CancellationToken>,
    duplicate_activity: Option<activity_task_reporter::ActivityTaskReporter>,
    confirm_duplicate_trash: Option<(cleanup::DuplicateFile, cleanup::DuplicateFile, [u8; 32])>,
    pending_duplicate_trash: Option<Receiver<Result<String, String>>>,
    duplicate_trash_notice: Option<Result<String, String>>,
    empty_folder_report: Option<cleanup::EmptyFolderReport>,
    empty_folder_error: Option<String>,
    pending_empty_folder_scan:
        Option<Receiver<Result<cleanup::EmptyFolderReport, cleanup::EmptyFolderScanError>>>,
    empty_folder_scan_progress: Option<Receiver<cleanup::EmptyFolderScanProgress>>,
    empty_folder_scan_cancel: Option<archives::CancellationToken>,
    confirm_empty_folder_trash: Option<std::path::PathBuf>,
    pending_empty_folder_trash: Option<Receiver<Result<String, String>>>,
    empty_folder_activity: Option<activity_task_reporter::ActivityTaskReporter>,
    empty_folder_trash_notice: Option<Result<String, String>>,
    orphan_report: Option<macos_orphans::ScanReport>,
    orphan_error: Option<String>,
    pending_orphan_scan: Option<Receiver<Result<macos_orphans::ScanReport, String>>>,
    confirm_orphan_trash: Option<macos_orphans::OrphanCandidate>,
    pending_orphan_trash: Option<Receiver<Result<String, String>>>,
    orphan_trash_notice: Option<Result<String, String>>,
    screenshot_displays: Vec<screenshots::DisplayInfo>,
    screenshot_displays_loaded: bool,
    selected_screenshot_display: Option<u32>,
    pending_screenshot_displays: Option<Receiver<Result<Vec<screenshots::DisplayInfo>, String>>>,
    pending_screenshot_capture: Option<Receiver<Result<screenshots::CaptureFrame, String>>>,
    pending_screenshot_clipboard_load: Option<Receiver<Result<screenshots::CaptureFrame, String>>>,
    screenshot_frame: Option<std::sync::Arc<screenshots::CaptureFrame>>,
    screenshot_texture: Option<egui::TextureHandle>,
    screenshot_crop: Option<[f32; 4]>,
    screenshot_drag_start: Option<egui::Pos2>,
    screenshot_tool: screenshots_annotations::Tool,
    screenshot_ink_index: usize,
    screenshot_stroke_width: f32,
    screenshot_annotations: Vec<screenshots_annotations::Annotation>,
    screenshot_draft: Option<screenshots_annotations::Annotation>,
    screenshot_undo: Vec<Vec<screenshots_annotations::Annotation>>,
    screenshot_redo: Vec<Vec<screenshots_annotations::Annotation>>,
    pending_screenshot_save: Option<Receiver<Result<String, String>>>,
    pending_screenshot_clipboard_copy: Option<Receiver<Result<String, String>>>,
    pending_screenshot_pin: Option<Receiver<Result<screenshots::CapturePreview, String>>>,
    screenshot_pinned_texture: Option<egui::TextureHandle>,
    pending_screenshot_ocr: Option<Receiver<Result<String, String>>>,
    screenshot_ocr_text: Option<String>,
    screenshot_notice: Option<Result<String, String>>,
    monitor_snapshot: Option<monitoring::Snapshot>,
    monitor_snapshot_at: Option<std::time::Instant>,
    monitor_cpu_history: std::collections::VecDeque<(std::time::Instant, f32)>,
    monitor_error: Option<String>,
    monitor_loaded: bool,
    monitor_auto_refresh: bool,
    monitor_process_sort: monitoring::ProcessSort,
    monitor_last_refresh: Option<std::time::Instant>,
    pending_monitoring: Option<Receiver<Result<monitoring::Snapshot, String>>>,
    #[cfg(windows)]
    windows_kudu_performance_panel: windows_kudu_performance_panel::WindowsKuduPerformancePanel,
    #[cfg(any(windows, unix))]
    kudu_performance_diagnostics_panel:
        Option<kudu_performance_diagnostics_panel::KuduPerformanceDiagnosticsPanel>,
    #[cfg(any(windows, unix))]
    kudu_performance_diagnostics_error: Option<String>,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray: Option<application_tray::ApplicationTray>,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray_error: Option<String>,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray_window_hidden: bool,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray_initial_state_applied: bool,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray_notice_shown: bool,
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    application_tray_exit_requested: bool,
    #[cfg(windows)]
    process_management_panel: process_management_ui::ProcessManagementPanel,
    #[cfg(target_os = "macos")]
    menu_bar_tray_attempted: bool,
    #[cfg(target_os = "macos")]
    menu_bar_tray: Option<menu_bar_tray::MenuBarTray>,
    #[cfg(target_os = "macos")]
    menu_bar_tray_error: Option<String>,
    #[cfg(target_os = "macos")]
    menu_bar_settings: menu_bar_settings::MenuBarSettings,
    #[cfg(target_os = "macos")]
    menu_bar_settings_notice: Option<String>,
    #[cfg(target_os = "macos")]
    menu_bar_settings_error: Option<String>,
    #[cfg(target_os = "macos")]
    menu_bar_settings_available: bool,
    #[cfg(target_os = "macos")]
    menu_bar_agent_status: Option<menu_bar_agent::Status>,
    #[cfg(target_os = "macos")]
    pending_menu_bar_agent: Option<Receiver<Result<menu_bar_agent::Status, String>>>,
    #[cfg(target_os = "macos")]
    menu_bar_agent_error: Option<String>,
    #[cfg(target_os = "macos")]
    main_app_login_item_status: Option<objc2_service_management::SMAppServiceStatus>,
    #[cfg(target_os = "macos")]
    pending_main_app_login_item:
        Option<Receiver<Result<objc2_service_management::SMAppServiceStatus, String>>>,
    #[cfg(target_os = "macos")]
    main_app_login_item_error: Option<String>,
    #[cfg(target_os = "macos")]
    main_app_login_item_changing: bool,
    #[cfg(target_os = "macos")]
    menu_bar_agent_start_after_check: bool,
    #[cfg(target_os = "macos")]
    desktop_overlay_configured_macos: bool,
    confirm_process_termination: Option<monitoring::ProcessRow>,
    process_termination_target: Option<monitoring::ProcessRow>,
    pending_process_termination: Option<Receiver<Result<String, String>>>,
    process_notice: Option<Result<String, String>>,
    automation: memory_automation::State,
    activity_task_center: activity_task_center::ActivityTaskCenter,
    activity_task_handle: activity_task_handle::ActivityTaskHandle,
    activity_task_category_filter: Option<String>,
    automation_last_saved: std::time::Instant,
    automation_notice: Option<String>,
    automation_process_name: String,
    confirm_auto_purge: bool,
    confirm_manual_purge: bool,
    pending_memory_purge: Option<(
        memory_automation_ui::PurgeOrigin,
        Receiver<Result<(), String>>,
    )>,
    memory_purge_notice: Option<Result<(), String>>,
    startup_report: Option<StartupScanReport>,
    pending_startup_scan: Option<Receiver<Result<StartupScanReport, String>>>,
    startup_scan_attempted: bool,
    startup_boot_trace: Option<StartupBootTrace>,
    pending_startup_boot_trace: Option<Receiver<Result<StartupBootTrace, String>>>,
    startup_boot_trace_attempted: bool,
    pending_startup_action: Option<Receiver<Result<(), String>>>,
    startup_action_context: Option<(String, String)>,
    startup_confirmation: Option<(StartupItem, startup_ui::StartupAction)>,
    ccleaner_autostart_confirmation_open: bool,
    startup_error: Option<String>,
    startup_boot_trace_error: Option<String>,
    startup_message: Option<String>,
    startup_search: String,
    startup_source: Option<StartupSource>,
    startup_shown: usize,
    linux_startup_report: Option<startup::LinuxStartupReport>,
    pending_linux_startup_scan: Option<Receiver<Result<startup::LinuxStartupReport, String>>>,
    linux_startup_scan_attempted: bool,
    pending_linux_startup_action: Option<Receiver<Result<(), String>>>,
    linux_startup_action_context: Option<(String, String)>,
    linux_startup_confirmation: Option<(startup::LinuxStartupItem, startup_ui::LinuxStartupAction)>,
    linux_startup_error: Option<String>,
    linux_startup_message: Option<String>,
    linux_startup_search: String,
    linux_startup_shown: usize,
    mac_startup_report: Option<startup_macos::MacStartupReport>,
    pending_mac_startup_scan: Option<Receiver<Result<startup_macos::MacStartupReport, String>>>,
    mac_startup_scan_attempted: bool,
    pending_mac_startup_action: Option<Receiver<Result<(), String>>>,
    mac_startup_action_context: Option<(String, String)>,
    mac_startup_confirmation: Option<(startup_macos::MacStartupItem, startup_ui::MacStartupAction)>,
    mac_startup_error: Option<String>,
    mac_startup_message: Option<String>,
    mac_startup_search: String,
    mac_startup_shown: usize,
    scan_report: Option<security::ScanReport>,
    defender_status: Option<app_core::defender_status::DefenderStatus>,
    defender_loaded: bool,
    pending_defender_status: Option<Receiver<app_core::defender_status::DefenderStatus>>,
    defender_operations: defender_ui::Operations,
    yara_operations: yara_ui::Operations,
    definition_update_operations: definition_update_ui::Operations,
    combined_scan_operations: combined_scan_ui::Operations,
    rootkit_operations: rootkit_ui::Operations,
    engine_settings_operations: engine_settings_ui::Operations,
    scan_error: Option<String>,
    pending_security_scan: Option<Receiver<Result<security::ScanReport, String>>>,
    security_scan_target: Option<String>,
    security_scan_scheduled: bool,
    pending_quarantine: Option<(
        security::QuarantineCandidate,
        Receiver<Result<String, String>>,
    )>,
    confirm_quarantine: Option<security::QuarantineCandidate>,
    quarantine_notice: Option<Result<String, String>>,
    signature_update: Option<signature_update::UpdateReport>,
    signature_update_error: Option<String>,
    pending_signature_update: Option<Receiver<Result<signature_update::UpdateReport, String>>>,
    malware_marker_report: Option<malware_markers::Report>,
    malware_marker_error: Option<String>,
    pending_malware_marker_scan: Option<Receiver<Result<malware_markers::Report, String>>>,
    process_visibility_report: Option<process_visibility::Report>,
    process_visibility_error: Option<String>,
    pending_process_visibility_scan: Option<Receiver<Result<process_visibility::Report, String>>>,
    network_process_report: Option<network_processes::Report>,
    network_process_error: Option<String>,
    pending_network_process_scan: Option<Receiver<Result<network_processes::Report, String>>>,
    permission_audit_report: Option<permission_audit::Report>,
    permission_audit_error: Option<String>,
    pending_permission_audit: Option<Receiver<Result<permission_audit::Report, String>>>,
    #[cfg(target_os = "macos")]
    macos_firewall_panel: macos_firewall_panel::MacosFirewallPanel,
    machunt_audit_report: Option<machunt_audit::Report>,
    machunt_audit_error: Option<String>,
    machunt_export_succeeded: Option<bool>,
    pending_machunt_audit: Option<Receiver<Result<machunt_audit::Report, String>>>,
    machunt_deep_log_enabled: bool,
    launch_item_report: Option<launch_items::Report>,
    launch_item_audit_error: Option<String>,
    pending_launch_item_audit: Option<Receiver<Result<launch_items::Report, String>>>,
    composite_security_report: Option<composite_audit::Report>,
    composite_security_error: Option<String>,
    pending_composite_security_scan: Option<Receiver<Result<composite_audit::Report, String>>>,
    composite_security_scheduled: bool,
    community_signature_update: Option<community_signatures::UpdateReport>,
    community_signature_update_error: Option<String>,
    pending_community_signature_update:
        Option<Receiver<Result<community_signatures::UpdateReport, String>>>,
    hosts_preview: Option<HostsUpdatePreview>,
    pending_hosts_preview: Option<Receiver<Result<HostsUpdatePreview, String>>>,
    hosts_preview_task: Option<activity_task_reporter::ActivityTaskReporter>,
    hosts_integrity_report: Option<hosts::IntegrityReport>,
    hosts_integrity_error: Option<String>,
    pending_hosts_integrity: Option<Receiver<Result<hosts::IntegrityReport, String>>>,
    hosts_integrity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    pending_hosts_apply: Option<Receiver<Result<String, String>>>,
    hosts_apply_task: Option<activity_task_reporter::ActivityTaskReporter>,
    hosts_notice: Option<Result<String, String>>,
    confirm_hosts_apply: bool,
    archive_path: String,
    archive_password: zeroize::Zeroizing<String>,
    #[cfg(target_os = "macos")]
    archive_default_handler: Option<archives_ui::ArchiveDefaultHandlerRegistration>,
    #[cfg(target_os = "macos")]
    archive_default_handler_report: Option<archives_ui::ArchiveDefaultHandlerReport>,
    #[cfg(target_os = "macos")]
    open_finder_archive_when_idle: bool,
    archive_preview: Option<archives::ArchivePreview>,
    pending_archive_preview: Option<Receiver<Result<archives::ArchivePreview, String>>>,
    archive_preview_task: Option<activity_task_reporter::ActivityTaskReporter>,
    pending_archive_extract: Option<Receiver<Result<String, String>>>,
    archive_extract_progress: Option<archives::SharedProgress>,
    archive_extract_cancel: Option<archives::CancellationToken>,
    archive_extract_task: Option<activity_task_reporter::ActivityTaskReporter>,
    archive_notice: Option<Result<String, String>>,
    confirm_archive_extract: bool,
    archive_tab: archives_ui::ArchiveTab,
    compression_path: String,
    compression_inputs: Vec<std::path::PathBuf>,
    compression_format: archives::CompressionFormat,
    compression_preview: Option<archives::CompressionPreview>,
    pending_compression_preview: Option<Receiver<Result<archives::CompressionPreview, String>>>,
    compression_preview_task: Option<activity_task_reporter::ActivityTaskReporter>,
    pending_compression: Option<Receiver<Result<String, String>>>,
    compression_progress: Option<archives::SharedProgress>,
    compression_cancel: Option<archives::CancellationToken>,
    compression_task: Option<activity_task_reporter::ActivityTaskReporter>,
    compression_notice: Option<Result<String, String>>,
    confirm_compression: bool,
    download_directory: String,
    download_link: String,
    download_torrent_path: String,
    download_engine: Option<downloads::Engine>,
    download_tasks: Vec<downloads::Task>,
    download_error: Option<String>,
    download_notice: Option<Result<String, String>>,
    download_events: Vec<Result<String, String>>,
    download_last_refresh: Option<std::time::Instant>,
    pending_download_start: Option<Receiver<Result<downloads::Engine, String>>>,
    pending_download_refresh: Option<Receiver<Result<Vec<downloads::Task>, String>>>,
    download_tracker: downloads::DownloadTracker,
    pending_download_operation: Option<Receiver<Result<downloads::Change, String>>>,
    confirm_download_remove: Option<downloads::Task>,
}

impl UnifiedApp {
    pub(crate) fn record_session_error(&self, context: &str, error: &str, max_samples: usize) {
        self.activity_task_handle
            .record_sampled_session_error(context, error, max_samples);
    }

    fn persist_ui_preferences(&mut self) {
        self.preferences_error = self.preferences.save().err();
        if self.migration_save_warning.is_some() {
            self.migration_save_warning = self.preferences_error.clone();
        }
        if let Some(error) = self.preferences_error.as_deref() {
            self.record_preferences_save_error(error);
        }
    }

    pub(crate) fn record_preferences_save_error(&self, error: &str) {
        self.record_session_error("Save UI preferences", error, 3);
    }

    #[cfg(windows)]
    fn change_ccleaner_data_directory(&mut self, directory: Option<&std::path::Path>) {
        self.ccleaner_config_directory_error = None;
        self.ccleaner_config_directory_changed = false;
        let language = self.preferences.language;
        let busy = self.ccleaner_rule_store_panel.is_busy()
            || self.ccleaner_rule_execution_panel.is_busy()
            || self.ccleaner_rule_estimate_panel.is_busy();
        if busy {
            self.ccleaner_config_directory_error = Some(
                language::text(language, "ccleaner_data_directory_busy").to_owned(),
            );
            return;
        }
        if self.ccleaner_rule_manager_panel.has_unsaved_changes() {
            if let Err(error) = self.ccleaner_rule_manager_panel.save_pending_changes() {
                self.ccleaner_config_directory_error = Some(error);
                return;
            }
        }
        match app_platform_windows::set_ccleaner_data_directory(directory) {
            Ok(_) => self.ccleaner_config_directory_locator_update_failed = false,
            Err(error) => {
                if error.stage.as_deref()
                    == Some(app_platform_windows::CCLEANER_DIRECTORY_LOCATOR_UPDATE_STAGE)
                {
                    if !self.ccleaner_config_directory_locator_update_failed {
                        self.record_session_error(
                            "Update Cleaner Plus data-directory locator",
                            "The selected Cleaner Plus data-directory locator could not be updated.",
                            3,
                        );
                        self.ccleaner_config_directory_locator_update_failed = true;
                    }
                } else {
                    self.record_session_error(
                        "Change Cleaner Plus data directory",
                        &error.to_string(),
                        3,
                    );
                }
                self.ccleaner_config_directory_error = Some(error.to_string());
                return;
            }
        }
        self.reload_ccleaner_rule_configuration();
        self.ccleaner_config_directory_changed = true;
    }

    #[cfg(windows)]
    fn reload_ccleaner_rule_configuration(&mut self) {
        let mut errors = Vec::new();
        let (builtin_rules, mut preferences) =
            match app_platform_windows::load_default_ccleaner_rules_for_manager() {
                Ok((rules, preferences)) => (rules, preferences),
                Err(error) => {
                    self.activity_task_handle.record_sampled_session_error(
                        "Reload Cleaner Plus built-in rules",
                        error.to_string(),
                        2,
                    );
                    errors.push(error.to_string());
                    (
                        Vec::new(),
                        app_core::ccleaner_rules::CcleanerRuleManagerPreferences::default(),
                    )
                }
            };
        let custom_rules = match app_platform_windows::load_custom_ccleaner_rules() {
            Ok(rules) => rules,
            Err(error) => {
                self.activity_task_handle.record_sampled_session_error(
                    "Reload Cleaner Plus custom rules",
                    error.to_string(),
                    2,
                );
                errors.push(error.to_string());
                Vec::new()
            }
        };
        if preferences.rule_type_order.is_empty() {
            match app_platform_windows::import_legacy_ccleaner_rule_type_order(
                &builtin_rules,
                &custom_rules,
            ) {
                Ok(Some(order)) => preferences.rule_type_order = order,
                Ok(None) => {}
                Err(error) => {
                    self.activity_task_handle.record_sampled_session_error(
                        "Reload Cleaner Plus legacy rule order",
                        error.to_string(),
                        2,
                    );
                    errors.push(error.to_string());
                }
            }
        }
        let load_error = (!errors.is_empty()).then(|| errors.join(" "));
        let visible_builtin_rules = app_core::ccleaner_rules::visible_builtin_ccleaner_rules(
            &builtin_rules,
            &preferences,
        );
        let estimate_rules = app_core::ccleaner_rules::merge_ccleaner_rule_sets(
            &builtin_rules,
            &custom_rules,
            &preferences.rule_type_order,
        )
        .into_iter()
        .filter(|rule| {
            rule.is_custom
                || !preferences
                    .deleted_builtin_rule_identities
                    .contains(&app_core::ccleaner_rules::ccleaner_rule_identity(rule))
        })
        .collect::<Vec<_>>();
        self.ccleaner_rule_manager_panel.replace_loaded_rule_set(
            builtin_rules,
            custom_rules.clone(),
            preferences,
            load_error.clone(),
        );
        self.ccleaner_rule_estimate_panel.set_rule_set(
            estimate_rules,
            visible_builtin_rules.len(),
            custom_rules.len(),
        );
        self.ccleaner_rule_estimate_panel
            .set_rule_load_error(load_error);
        self.ccleaner_rule_execution_panel.invalidate();
        self.ccleaner_rule_store_panel = ccleaner_rule_store_panel::CcleanerRuleStorePanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsCcleanerRuleStore::default()),
        );
        self.ccleaner_rule_store_tab_active = false;
        self.ccleaner_rule_estimate_tab_active = false;
    }

    pub(crate) fn windows_uninstaller_operations_busy(&self) -> bool {
        #[cfg(windows)]
        {
            self.windows_uninstaller_panel.is_busy()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn windows_package_operations_busy(&self) -> bool {
        self.windows_package_manager_operations_busy()
            || self
                .windows_software_updater_panel
                .as_ref()
                .is_some_and(software_updater::SoftwareUpdaterPanel::is_busy)
            || self.windows_software_update_history_receiver.is_some()
    }

    pub(crate) fn windows_package_manager_operations_busy(&self) -> bool {
        self.pending_windows_updates.is_some()
            || self.pending_windows_update.is_some()
            || self.running_windows_update.is_some()
            || self.confirm_windows_package_action.is_some()
            || self.pending_windows_package_action.is_some()
            || self.running_windows_package_action.is_some()
    }

    pub(crate) fn windows_software_operations_busy(&self) -> bool {
        self.windows_software_operations_busy_excluding_windows_clear() || {
            #[cfg(windows)]
            {
                self.win11_debloat_panel.busy() || self.windows_clear_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    fn windows_software_operations_busy_excluding_windows_clear(&self) -> bool {
        self.windows_software_operations_busy_excluding_win11_debloat() || {
            #[cfg(windows)]
            {
                self.win11_debloat_panel.busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    fn windows_software_operations_busy_excluding_win11_debloat(&self) -> bool {
        self.windows_software_operations_busy_excluding_schedule()
            || self.kudu_schedule_execution_busy()
    }

    fn windows_software_operations_busy_excluding_schedule(&self) -> bool {
        self.windows_package_operations_busy() || self.windows_uninstaller_operations_busy() || {
            #[cfg(windows)]
            {
                self.app_space.busy()
                    || self.kudu_cleanup_receipts.busy()
                    || self.scheduled_cleanup_panel.busy()
                    || self.kudu_context_menu_panel.busy()
                    || self.windows_association_restore_panel.is_busy()
                    || self.windows_activation_panel.is_busy()
                    || self.kudu_service_manager_panel.busy()
                    || self.kudu_recovery_panel.busy()
                    || self.kudu_driver_manager_panel.busy()
                    || self.kudu_debloater_panel.busy()
                    || self.kudu_game_mode_panel.busy()
                    || self.win11_upgrade_compatibility_panel.busy()
                    || self.compute_sharing_panel.is_busy()
                    || self.user_data_migration_panel.is_busy()
                    || self.software_move_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    fn kudu_schedule_execution_busy(&self) -> bool {
        #[cfg(windows)]
        {
            self.kudu_schedule_runner.is_busy() || self.kudu_schedule_runtime.has_active_run()
        }
        #[cfg(unix)]
        {
            self.posix_kudu_schedule_runner.is_busy()
                || self.posix_kudu_schedule_runtime.has_active_run()
        }
        #[cfg(not(any(windows, unix)))]
        {
            false
        }
    }

    fn persist_macports_install_queue(&mut self) {
        self.install_queue_error = macports_install_queue::save(&self.install_queue).err();
        if self.install_queue_error.is_none() {
            self.install_queue_notice = None;
        }
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn update_application_tray(&mut self, context: &egui::Context) {
        if self.preferences.application_tray_enabled && self.application_tray.is_none() {
            match application_tray::ApplicationTray::install(self.preferences.language) {
                Ok(tray) => {
                    self.application_tray = Some(tray);
                    self.application_tray_error = None;
                }
                Err(error) => {
                    self.preferences.application_tray_enabled = false;
                    self.preferences.application_tray_start_hidden = false;
                    self.persist_ui_preferences();
                    self.application_tray_error = Some(error);
                }
            }
        } else if !self.preferences.application_tray_enabled {
            self.application_tray.take();
            if self.application_tray_window_hidden {
                self.restore_application_window(context);
            }
        }

        let action = self.application_tray.as_mut().and_then(|tray| {
            tray.update_language(self.preferences.language);
            tray.poll_action()
        });
        match action {
            Some(application_tray_action::Action::Restore) => {
                self.restore_application_window(context);
            }
            Some(application_tray_action::Action::ToggleVisibility) => {
                let minimized = context.input(|input| input.viewport().minimized == Some(true));
                if self.application_tray_window_hidden || minimized {
                    self.restore_application_window(context);
                } else {
                    self.hide_application_window_to_tray(context);
                }
            }
            Some(application_tray_action::Action::Quit) => {
                self.quit_application_window(context);
            }
            None => {}
        }

        if !self.application_tray_initial_state_applied {
            self.application_tray_initial_state_applied = true;
            if self.preferences.application_tray_enabled
                && self.preferences.application_tray_start_hidden
                && self.application_tray.is_some()
            {
                self.hide_application_window_to_tray(context);
            }
        }

        if self.application_tray.is_none() {
            return;
        }
        let close_requested = context.input(|input| input.viewport().close_requested());
        if close_requested && !self.application_tray_exit_requested {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_application_window_to_tray(context);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let minimized = context.input(|input| input.viewport().minimized == Some(true));
            if minimized && !self.application_tray_window_hidden {
                self.hide_application_window_to_tray(context);
            }
        }
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn restore_application_window(&mut self, context: &egui::Context) {
        if self.application_tray_exit_requested {
            return;
        }
        self.application_tray_window_hidden = false;
        #[cfg(target_os = "macos")]
        macos_window::restore(context);
        #[cfg(not(target_os = "macos"))]
        {
            context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            context.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn quit_application_window(&mut self, context: &egui::Context) {
        self.application_tray_exit_requested = true;
        context.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    fn hide_application_window_to_tray(&mut self, context: &egui::Context) {
        if self.application_tray.is_none() || self.application_tray_window_hidden {
            return;
        }
        self.application_tray_window_hidden = true;
        context.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        if self.application_tray_notice_shown {
            return;
        }
        self.application_tray_notice_shown = true;
        let mut notification = notify_rust::Notification::new();
        notification
            .summary(language::text(
                self.preferences.language,
                if cfg!(target_os = "macos") {
                    "macos_application_tray_settings"
                } else {
                    "application_tray_settings"
                },
            ))
            .body(language::text(
                self.preferences.language,
                if cfg!(target_os = "macos") {
                    "macos_application_tray_hidden_notification"
                } else {
                    "application_tray_hidden_notification"
                },
            ))
            .timeout(notify_rust::Timeout::Milliseconds(2500));
        let _ = notification.show();
    }

    fn new(context: &egui::Context) -> Self {
        #[cfg(target_os = "macos")]
        macos_window::connect(context);
        cjk_font::install_cjk_fallback(context);
        let (mut preferences, preferences_error, migration_save_warning) =
            match user_preferences::UserPreferences::load() {
                Ok((preferences, warning)) => (preferences, warning.clone(), warning),
                Err(error) => (user_preferences::UserPreferences::default(), Some(error), None),
            };
        if !preferences.application_tray_enabled {
            preferences.application_tray_start_hidden = false;
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        tray_event_dispatcher::initialize();
        let (install_queue, install_queue_notice, install_queue_error) =
            match macports_install_queue::load() {
                Ok((queue, notice)) => (queue, notice, None),
                Err(error) => (Vec::new(), None, Some(error)),
            };
        app_material::apply_theme_preference(context, preferences.theme.into());
        let theme = theme_mode(context.theme());
        let (activity_task_center, activity_task_handle) =
            activity_task_center::ActivityTaskCenter::new();
        if let Some(error) = preferences_error.as_deref() {
            activity_task_handle.record_sampled_session_error(
                "Load UI preferences",
                error,
                3,
            );
        }
        if let Some(error) = install_queue_error.as_deref() {
            activity_task_handle.record_sampled_session_error(
                "Load package operation queue",
                error,
                3,
            );
        }
        #[cfg(windows)]
        let stale_uninstall_panel = stale_uninstall_panel::StaleUninstallPanel::new(
            activity_task_handle.clone(),
            std::sync::Arc::new(app_platform_windows::WindowsStaleUninstallScanner),
            std::sync::Arc::new(app_platform_windows::WindowsStaleUninstallMaintenance),
        );
        #[cfg(windows)]
        let mut legacy_ccleaner_config_migration_panel =
            legacy_ccleaner_config_migration_ui::LegacyCcleanerConfigMigrationPanel::new(
                activity_task_handle.clone(),
            );
        #[cfg(windows)]
        if !preferences.ccleaner_legacy_migration_acknowledged {
            legacy_ccleaner_config_migration_panel
                .check_for_startup_prompt(preferences.language);
        }
        #[cfg(windows)]
        let windows_system_audit_panel = Some(system_audit_panel::SystemAuditPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsPlatform),
            std::sync::Arc::new(app_platform_windows::WindowsSystemMetrics),
            std::sync::Arc::new(app_platform_windows::WindowsDefenderStatus),
            std::sync::Arc::new(app_platform_windows::WindowsVersion),
            std::sync::Arc::new(app_platform_windows::WindowsInstalledApplications),
            std::sync::Arc::new(app_platform_windows::WindowsCleanupAudit),
            std::sync::Arc::new(app_platform_windows::WindowsAuditReportWriter),
            activity_task_handle.clone(),
        ));
        #[cfg(not(windows))]
        let windows_system_audit_panel = None;
        #[cfg(windows)]
        let windows_firewall_audit_panel =
            Some(windows_firewall_audit::KuduFirewallAuditPanel::new(
                std::sync::Arc::new(app_platform_windows::WindowsKuduFirewallAudit),
            ));
        #[cfg(not(windows))]
        let windows_firewall_audit_panel = None;
        #[cfg(windows)]
        let windows_cve_scanner_panel = Some(windows_cve_scanner::KuduCveScannerPanel::new(
            std::sync::Arc::new(
                windows_cve_scanner_provider::ReadOnlySavedKuduCveScannerProvider,
            ),
        ));
        #[cfg(not(windows))]
        let windows_cve_scanner_panel = None;
        #[cfg(windows)]
        let windows_app_privacy_panel = Some(
            windows_app_privacy_panel::WindowsAppPrivacyPanel::new(std::sync::Arc::new(
                app_platform_windows::WindowsKuduAppPrivacy,
            )),
        );
        #[cfg(not(windows))]
        let windows_app_privacy_panel = None;
        #[cfg(windows)]
        let windows_privacy_settings_panel =
            Some(windows_privacy_settings_panel::WindowsPrivacySettingsPanel::new());
        #[cfg(not(windows))]
        let windows_privacy_settings_panel = None;
        #[cfg(windows)]
        let kudu_settings: std::sync::Arc<dyn app_core::kudu_config::KuduSettingsProvider> =
            std::sync::Arc::new(app_platform_windows::WindowsKuduSettingsStore);
        #[cfg(unix)]
        let kudu_settings: std::sync::Arc<dyn app_core::kudu_config::KuduSettingsProvider> =
            std::sync::Arc::new(app_platform_posix::PosixKuduSettingsStore);
        #[cfg(any(windows, unix))]
        let kudu_settings_panel =
            kudu_settings_panel::KuduSettingsPanel::new(std::sync::Arc::clone(&kudu_settings));
        #[cfg(any(windows, unix))]
        let (kudu_performance_diagnostics_panel, kudu_performance_diagnostics_error) =
            match kudu_performance_diagnostics_runtime::KuduPerformanceDiagnosticsRuntime::new(
                std::sync::Arc::clone(&kudu_settings),
            ) {
                Ok(runtime) => (
                    Some(kudu_performance_diagnostics_panel::KuduPerformanceDiagnosticsPanel::new(
                        runtime.store,
                        runtime.service,
                    )),
                    None,
                ),
                Err(error) => (None, Some(error)),
            };
        #[cfg(windows)]
        let windows_association_restore_panel =
            association_restore_panel::AssociationRestorePanel::new(activity_task_handle.clone());
        #[cfg(windows)]
        let kudu_context_menu_panel = kudu_context_menu_panel::KuduContextMenuPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduContextMenuProvider::default()),
            std::sync::Arc::clone(&kudu_settings),
            activity_task_handle.clone(),
        );
        #[cfg(windows)]
        let windows_activation_panel = windows_activation_panel::WindowsActivationPanel::new(
            std::sync::Arc::new(windows_activation_adapter::WindowsActivationPanelAdapter::new()),
        );
        #[cfg(windows)]
        let kudu_service_manager_panel = kudu_service_manager_panel::KuduServiceManagerPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduServiceManager),
            activity_task_handle.clone(),
        );
        #[cfg(windows)]
        let registry_backup_provider: std::sync::Arc<
            dyn app_core::kudu_registry_backup::KuduRegistryBackupProvider,
        > = std::sync::Arc::new(app_platform_windows::WindowsKuduRegistryBackup);
        #[cfg(windows)]
        let recovery_provider: std::sync::Arc<dyn app_core::kudu_recovery::KuduRecoveryProvider> =
            std::sync::Arc::new(app_platform_windows::WindowsKuduRecovery);
        #[cfg(windows)]
        let kudu_recovery_panel = kudu_recovery_panel::KuduRecoveryPanel::new(
            std::sync::Arc::clone(&recovery_provider),
            std::sync::Arc::clone(&registry_backup_provider),
        );
        #[cfg(windows)]
        let (kudu_driver_backup_root, kudu_driver_backup_root_error) =
            match app_platform_windows::resolve_kudu_driver_backup_root(kudu_settings.as_ref()) {
                Ok(path) => (path, None),
                Err(error) => (std::path::PathBuf::new(), Some(error)),
            };
        #[cfg(windows)]
        let kudu_driver_manager_panel = kudu_driver_manager_panel::KuduDriverManagerPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduDriverManager::new(
                std::sync::Arc::clone(&kudu_settings),
                kudu_driver_backup_root.clone(),
            )),
            kudu_driver_backup_root_error,
        );
        #[cfg(windows)]
        let kudu_debloater_panel = kudu_debloater_panel::KuduDebloaterPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduDebloater),
            std::sync::Arc::new(app_platform_windows::WindowsKuduHistory::default()),
        );
        #[cfg(windows)]
        let win11_debloat_panel = win11_debloat_panel::Win11DebloatPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsWin11DebloatCatalog),
        );
        #[cfg(windows)]
        let win11_upgrade_compatibility_panel =
            win11_upgrade_compatibility_panel::Win11UpgradeCompatibilityPanel::new(
                std::sync::Arc::new(app_platform_windows::WindowsWin11UpgradeCompatibility),
            );
        #[cfg(windows)]
        let compute_sharing_panel = compute_sharing::ComputeSharingPanel::new(std::sync::Arc::new(
            app_platform_windows::WindowsComputeSharing,
        ));
        #[cfg(windows)]
        let user_data_migration_panel =
            user_data_migration_panel::UserDataMigrationPanel::new(
                std::sync::Arc::new(app_platform_windows::WindowsUserDataMigration),
                std::sync::Arc::new(app_platform_windows::WindowsDriveRoots),
            );
        #[cfg(windows)]
        let software_move_panel = software_move_panel::SoftwareMovePanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsSystemMetrics),
            std::sync::Arc::new(app_platform_windows::WindowsInstalledApplications),
            std::sync::Arc::new(app_platform_windows::WindowsSoftwareDirectoryScanner),
            std::sync::Arc::new(app_platform_windows::WindowsPortableMigrationExecutor),
            std::sync::Arc::new(app_platform_windows::WindowsDriveRoots),
            std::sync::Arc::new(|target, system_drive| {
                app_platform_windows::validate_software_move_target(target, system_drive)
                    .map_err(|error| error.to_string())
            }),
        );
        #[cfg(windows)]
        let kudu_game_mode_panel = kudu_game_mode_panel::KuduGameModePanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduGameMode),
            std::sync::Arc::clone(&kudu_settings),
        );
        #[cfg(windows)]
        let windows_kudu_cloud_agent = std::sync::Arc::new(
            app_platform_windows::WindowsKuduCloudAgent::new(std::sync::Arc::clone(&kudu_settings)),
        );
        #[cfg(windows)]
        let windows_kudu_cloud_panel = windows_kudu_cloud_panel::WindowsKuduCloudPanel::new(
            std::sync::Arc::clone(&windows_kudu_cloud_agent),
            std::sync::Arc::clone(&kudu_settings),
        );
        #[cfg(windows)]
        let windows_kudu_threat_monitor_panel =
            windows_kudu_threat_monitor_panel::WindowsKuduThreatMonitorPanel::new(
                std::sync::Arc::clone(&windows_kudu_cloud_agent),
            );
        #[cfg(windows)]
        let windows_kudu_breach_monitor_panel =
            windows_kudu_breach_monitor_panel::WindowsKuduBreachMonitorPanel::new(
                std::sync::Arc::new(
                    app_platform_windows::WindowsKuduBreachMonitorProvider::new(
                        std::sync::Arc::clone(&windows_kudu_cloud_agent),
                    ),
                ),
            );
        #[cfg(windows)]
        let (kudu_malware_quarantine_panel, kudu_malware_quarantine_error) =
            match kudu_malware_quarantine_panel::create_windows_panel() {
                Ok(panel) => (Some(panel), None),
                Err(error) => (None, Some(error)),
            };
        #[cfg(unix)]
        let posix_kudu_malware_panel = kudu_malware_quarantine_panel::create_posix_panel();
        #[cfg(target_os = "macos")]
        let (sparkle_recovery_sender, sparkle_recovery_receiver) = mpsc::channel();
        #[cfg(target_os = "macos")]
        std::thread::spawn(move || {
            let _ = sparkle_recovery_sender.send(sparkle_installer::recover_interrupted_installs());
        });
        #[cfg(windows)]
        let app_space = app_space::AppSpacePanel::new(activity_task_handle.clone());
        #[cfg(any(unix, windows))]
        let kudu_privacy_traces_panel =
            kudu_privacy_traces_panel::KuduPrivacyTracesPanel::default();
        #[cfg(windows)]
        let windows_clear_panel =
            windows_clear_panel::WindowsClearPanel::new(activity_task_handle.clone());
        #[cfg(any(windows, unix))]
        let kudu_schedule_host_busy =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(any(windows, unix))]
        let kudu_schedule_host_generation =
            std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        #[cfg(windows)]
        let schedule_store: std::sync::Arc<dyn app_core::kudu_schedule::KuduScheduleStore> =
            std::sync::Arc::new(app_platform_windows::WindowsKuduScheduleStore::new(
                std::sync::Arc::clone(&kudu_settings),
            ));
        #[cfg(unix)]
        let schedule_store: std::sync::Arc<dyn app_core::kudu_schedule::KuduScheduleStore> =
            std::sync::Arc::new(app_platform_posix::PosixKuduScheduleStore::new(
                std::sync::Arc::clone(&kudu_settings),
            ));
        #[cfg(windows)]
        let schedule_busy_signal = std::sync::Arc::clone(&kudu_schedule_host_busy);
        #[cfg(windows)]
        let schedule_generation_signal = std::sync::Arc::clone(&kudu_schedule_host_generation);
        #[cfg(windows)]
        let schedule_environment = std::sync::Arc::new(
            app_platform_windows::WindowsKuduScheduleEnvironment::new(
                std::sync::Arc::new(app_platform_windows::WindowsKuduGameMode),
                std::sync::Arc::new(move || {
                    schedule_busy_signal.load(std::sync::atomic::Ordering::Acquire)
                }),
                std::sync::Arc::new(move || {
                    schedule_generation_signal.load(std::sync::atomic::Ordering::Acquire)
                }),
            ),
        );
        #[cfg(unix)]
        let schedule_busy_signal = std::sync::Arc::clone(&kudu_schedule_host_busy);
        #[cfg(unix)]
        let schedule_generation_signal = std::sync::Arc::clone(&kudu_schedule_host_generation);
        #[cfg(unix)]
        let schedule_environment = std::sync::Arc::new(
            app_platform_posix::PosixKuduScheduleEnvironment::new(
                std::sync::Arc::new(move || {
                    schedule_busy_signal.load(std::sync::atomic::Ordering::Acquire)
                }),
                std::sync::Arc::new(move || {
                    schedule_generation_signal.load(std::sync::atomic::Ordering::Acquire)
                }),
            ),
        );
        #[cfg(windows)]
        let kudu_schedule_runtime = std::sync::Arc::new(
            app_platform_windows::WindowsKuduScheduleRuntimeProvider::new(
                std::sync::Arc::clone(&schedule_store),
                std::sync::Arc::new(app_platform_windows::WindowsKuduScheduleClock),
                schedule_environment,
            ),
        );
        #[cfg(unix)]
        let posix_kudu_schedule_runtime = std::sync::Arc::new(
            app_platform_posix::PosixKuduScheduleRuntimeProvider::new(
                std::sync::Arc::clone(&schedule_store),
                schedule_environment,
            ),
        );
        #[cfg(windows)]
        let schedule_start_error = kudu_schedule_runtime.start().err();
        #[cfg(unix)]
        let schedule_start_error = posix_kudu_schedule_runtime.start().err();
        #[cfg(windows)]
        let schedule_runtime_provider: std::sync::Arc<
            dyn app_core::kudu_schedule::KuduScheduleRuntimeProvider,
        > = kudu_schedule_runtime.clone();
        #[cfg(unix)]
        let schedule_runtime_provider: std::sync::Arc<
            dyn app_core::kudu_schedule::KuduScheduleRuntimeProvider,
        > = posix_kudu_schedule_runtime.clone();
        #[cfg(windows)]
        let kudu_schedules_panel = kudu_schedules_panel::KuduSchedulesPanel::new(
            schedule_store,
            schedule_runtime_provider,
            schedule_start_error,
            kudu_schedules_panel::KuduSchedulesFeatures::windows(),
        );
        #[cfg(unix)]
        let kudu_schedules_panel = kudu_schedules_panel::KuduSchedulesPanel::new(
            schedule_store,
            schedule_runtime_provider,
            schedule_start_error,
            kudu_schedules_panel::KuduSchedulesFeatures::posix_scan_only(),
        );
        #[cfg(unix)]
        let posix_schedule_system_cleaner: std::sync::Arc<
            dyn app_core::kudu_system_cleaner::KuduSystemCleanerProvider,
        > = std::sync::Arc::new(app_platform_posix::PosixKuduSystemCleaner::new(
            std::sync::Arc::clone(&kudu_settings),
        ));
        #[cfg(unix)]
        let posix_schedule_history: std::sync::Arc<dyn app_core::kudu_history::KuduScanHistoryStore> =
            std::sync::Arc::new(app_platform_posix::PosixKuduScanHistory::default());
        #[cfg(unix)]
        let posix_kudu_schedule_runner = posix_kudu_schedule_runner::PosixKuduScheduleRunner::new(
            std::sync::Arc::clone(&posix_kudu_schedule_runtime),
            posix_schedule_system_cleaner,
            posix_schedule_history,
        );
        #[cfg(unix)]
        let posix_manual_system_cleaner: std::sync::Arc<
            dyn app_core::kudu_system_cleaner::KuduSystemCleanerProvider,
        > = std::sync::Arc::new(app_platform_posix::PosixKuduSystemCleaner::new(
            std::sync::Arc::clone(&kudu_settings),
        ));
        #[cfg(unix)]
        let posix_cleanup_history: std::sync::Arc<
            dyn app_core::kudu_history::KuduCleanupReceiptStore,
        > = std::sync::Arc::new(app_platform_posix::PosixKuduScanHistory::with_settings(
            std::sync::Arc::clone(&kudu_settings),
        ));
        #[cfg(unix)]
        let posix_system_cleanup_panel = posix_system_cleanup_panel::PosixSystemCleanupPanel::new(
            activity_task_handle.clone(),
            std::sync::Arc::clone(&posix_manual_system_cleaner),
            std::sync::Arc::clone(&posix_cleanup_history),
            std::sync::Arc::clone(&kudu_settings),
        );
        #[cfg(unix)]
        let kudu_cleanup_receipts = kudu_cleanup_receipts::KuduCleanupReceiptsPanel::new(
            posix_manual_system_cleaner,
            posix_cleanup_history,
            None,
        );
        #[cfg(windows)]
        let schedule_registry_cleaner: std::sync::Arc<
            dyn app_core::kudu_registry_cleaner::KuduRegistryCleanerProvider,
        > = std::sync::Arc::new(
            app_platform_windows::WindowsKuduRegistryCleaner::with_stores(
                std::sync::Arc::clone(&registry_backup_provider),
                std::sync::Arc::clone(&recovery_provider),
            ),
        );
        #[cfg(windows)]
        let schedule_driver_manager: std::sync::Arc<
            dyn app_core::kudu_driver_manager::KuduDriverManagerProvider,
        > = std::sync::Arc::new(app_platform_windows::WindowsKuduDriverManager::new(
            std::sync::Arc::clone(&kudu_settings),
            kudu_driver_backup_root,
        ));
        #[cfg(windows)]
        let schedule_software_updater: std::sync::Arc<
            dyn app_core::kudu_software_updater::KuduSoftwareUpdaterProvider,
        > = std::sync::Arc::new(app_platform_windows::WindowsKuduSoftwareUpdater::default());
        #[cfg(windows)]
        let kudu_schedule_runner = kudu_schedule_runner::KuduScheduleRunner::new(
            kudu_schedule_runner::KuduScheduleRunnerServices {
                runtime: std::sync::Arc::clone(&kudu_schedule_runtime),
                system_cleaner: app_space.cleaner_provider(),
                registry_cleaner: schedule_registry_cleaner,
                recycle_bin: std::sync::Arc::new(
                    app_platform_windows::WindowsKuduRecycleBinProvider,
                ),
                driver_manager: schedule_driver_manager,
                software_updater: std::sync::Arc::clone(&schedule_software_updater),
                cve_scanner: std::sync::Arc::new(
                    windows_cve_scanner_provider::ReadOnlySavedKuduCveScannerProvider,
                ),
                settings: std::sync::Arc::clone(&kudu_settings),
                history: app_space.history_provider(),
            },
        );
        #[cfg(windows)]
        let windows_software_updater_panel = Some(software_updater::SoftwareUpdaterPanel::new(
            std::sync::Arc::clone(&schedule_software_updater),
            std::sync::Arc::clone(&kudu_settings),
        ));
        #[cfg(not(windows))]
        let windows_software_updater_panel = None;
        #[cfg(windows)]
        let mut ccleaner_rule_load_errors = Vec::new();
        #[cfg(windows)]
        let (ccleaner_manager_builtin_rules, mut ccleaner_rule_manager_preferences) =
            match app_platform_windows::load_default_ccleaner_rules_for_manager() {
                Ok((rules, preferences)) => (rules, preferences),
                Err(error) => {
                    activity_task_handle.record_sampled_session_error(
                        "Load Cleaner Plus built-in rules",
                        error.to_string(),
                        1,
                    );
                    ccleaner_rule_load_errors.push(error.to_string());
                    (
                        Vec::new(),
                        app_core::ccleaner_rules::CcleanerRuleManagerPreferences::default(),
                    )
                }
            };
        #[cfg(windows)]
        let ccleaner_builtin_rules = app_core::ccleaner_rules::visible_builtin_ccleaner_rules(
            &ccleaner_manager_builtin_rules,
            &ccleaner_rule_manager_preferences,
        );
        #[cfg(windows)]
        let ccleaner_custom_rules = match app_platform_windows::load_custom_ccleaner_rules() {
            Ok(rules) => rules,
            Err(error) => {
                activity_task_handle.record_sampled_session_error(
                    "Load Cleaner Plus custom rules",
                    error.to_string(),
                    1,
                );
                ccleaner_rule_load_errors.push(error.to_string());
                Vec::new()
            }
        };
        #[cfg(windows)]
        if ccleaner_rule_manager_preferences.rule_type_order.is_empty() {
            match app_platform_windows::import_legacy_ccleaner_rule_type_order(
                &ccleaner_manager_builtin_rules,
                &ccleaner_custom_rules,
            ) {
                Ok(Some(order)) => {
                    ccleaner_rule_manager_preferences.rule_type_order = order;
                }
                Ok(None) => {}
                Err(error) => {
                    activity_task_handle.record_sampled_session_error(
                        "Load Cleaner Plus legacy rule order",
                        error.to_string(),
                        1,
                    );
                    ccleaner_rule_load_errors.push(error.to_string());
                }
            }
        }
        #[cfg(windows)]
        let ccleaner_estimate_rules = app_core::ccleaner_rules::merge_ccleaner_rule_sets(
            &ccleaner_manager_builtin_rules,
            &ccleaner_custom_rules,
            &ccleaner_rule_manager_preferences.rule_type_order,
        )
        .into_iter()
        .filter(|rule| {
            rule.is_custom
                || !ccleaner_rule_manager_preferences
                    .deleted_builtin_rule_identities
                    .contains(&app_core::ccleaner_rules::ccleaner_rule_identity(rule))
        })
        .collect::<Vec<_>>();
        #[cfg(windows)]
        let ccleaner_rule_estimate_panel =
            ccleaner_rule_estimate_panel::CcleanerRuleEstimatePanel::new(
                std::sync::Arc::new(app_platform_windows::WindowsCcleanerRuleEstimator),
                activity_task_handle.clone(),
                ccleaner_estimate_rules,
                ccleaner_builtin_rules.len(),
                ccleaner_custom_rules.len(),
                (!ccleaner_rule_load_errors.is_empty())
                    .then(|| ccleaner_rule_load_errors.join(" ")),
            );
        #[cfg(windows)]
        let ccleaner_rule_manager_panel =
            ccleaner_rule_manager_panel::CcleanerRuleManagerPanel::new(
                std::sync::Arc::new(app_platform_windows::WindowsCcleanerRuleManager),
                activity_task_handle.clone(),
                ccleaner_manager_builtin_rules,
                ccleaner_custom_rules,
                ccleaner_rule_manager_preferences,
                (!ccleaner_rule_load_errors.is_empty())
                    .then(|| ccleaner_rule_load_errors.join(" ")),
            );
        #[cfg(windows)]
        let ccleaner_rule_execution_panel =
            ccleaner_rule_execution_panel::CcleanerRuleExecutionPanel::new(
                std::sync::Arc::new(
                    app_platform_windows::WindowsCcleanerRuleExecutionProvider::default(),
                ),
                activity_task_handle.clone(),
            );
        #[cfg(windows)]
        let ccleaner_rule_store_panel = ccleaner_rule_store_panel::CcleanerRuleStorePanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsCcleanerRuleStore::default()),
        );
        #[cfg(windows)]
        let ccleaner_space_usage_panel =
            ccleaner_space_usage_panel::CCleanerSpaceUsagePanel::new(
                activity_task_handle.clone(),
                std::sync::Arc::new(
                    app_platform_windows::WindowsCCleanerSpaceUsageProvider::default(),
                ),
            );
        #[cfg(windows)]
        let ccleaner_download_organizer_panel =
            ccleaner_download_organizer_panel::CCleanerDownloadOrganizerPanel::new(
                activity_task_handle.clone(),
                std::sync::Arc::new(
                    app_platform_windows::WindowsCCleanerDownloadOrganizer::default(),
                ),
            );
        #[cfg(windows)]
        let ccleaner_softlink_provider: std::sync::Arc<
            dyn app_core::ccleaner_softlink::CcleanerSoftlinkProvider,
        > = std::sync::Arc::new(app_platform_windows::WindowsCcleanerSoftlink);
        #[cfg(windows)]
        let ccleaner_softlink_panel = ccleaner_softlink_panel::CcleanerSoftlinkPanel::new(
            activity_task_handle.clone(),
            std::sync::Arc::clone(&ccleaner_softlink_provider),
        );
        #[cfg(windows)]
        let ccleaner_cache_migration_provider: std::sync::Arc<
            dyn app_core::ccleaner_cache_migration::CcleanerCacheMigrationProvider,
        > = std::sync::Arc::new(app_platform_windows::WindowsCcleanerCacheMigration::new(
            std::sync::Arc::clone(&ccleaner_softlink_provider),
        ));
        #[cfg(windows)]
        let ccleaner_cache_migration_panel =
            ccleaner_cache_migration_panel::CcleanerCacheMigrationPanel::new(
                activity_task_handle.clone(),
                ccleaner_cache_migration_provider,
            );
        #[cfg(windows)]
        let kudu_leftovers_provider =
            std::sync::Arc::new(app_platform_windows::WindowsKuduLeftoversScanner::default());
        #[cfg(windows)]
        let kudu_leftovers_scanner: std::sync::Arc<
            dyn app_core::kudu_leftovers::KuduLeftoversScanner,
        > = kudu_leftovers_provider.clone();
        #[cfg(windows)]
        let kudu_leftovers_cleaner: std::sync::Arc<
            dyn app_core::kudu_leftovers::KuduLeftoversCleaner,
        > = kudu_leftovers_provider;
        #[cfg(windows)]
        let kudu_leftovers_panel = kudu_leftovers_panel::KuduLeftoversPanel::new(
            kudu_leftovers_scanner,
            kudu_leftovers_cleaner,
        );
        #[cfg(windows)]
        let just_clean_c_drive_panel =
            just_clean_c_drive_panel::JustCleanCDrivePanel::new_windows();
        #[cfg(windows)]
        let kudu_cleanup_receipts = kudu_cleanup_receipts::KuduCleanupReceiptsPanel::new(
            app_space.cleaner_provider(),
            app_space.history_provider(),
            Some(app_space.history_provider()),
        );
        #[cfg(windows)]
        let kudu_invalid_shortcuts_panel =
            invalid_shortcuts::KuduInvalidShortcutsPanel::new(activity_task_handle.clone());
        #[cfg(windows)]
        let kudu_network_cleanup_panel = network_cleanup::KuduNetworkCleanupPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduNetworkCleanup::default()),
        );
        #[cfg(windows)]
        let kudu_registry_cleaner_panel = registry_cleaner::KuduRegistryCleanerPanel::new(
            activity_task_handle.clone(),
            std::sync::Arc::new(
                app_platform_windows::WindowsKuduRegistryCleaner::with_stores(
                    std::sync::Arc::clone(&registry_backup_provider),
                    std::sync::Arc::clone(&recovery_provider),
                ),
            ),
            app_space.history_provider(),
        );
        #[cfg(windows)]
        let kudu_disk_analyzer_panel = disk_analyzer::KuduDiskAnalyzerPanel::new(std::sync::Arc::new(
            app_platform_windows::WindowsKuduDiskAnalyzer,
        ));
        #[cfg(windows)]
        let kudu_disk_maintenance_panel =
            disk_maintenance::KuduDiskMaintenancePanel::new(std::sync::Arc::new(
                app_platform_windows::WindowsKuduDiskMaintenance::default(),
            ));
        #[cfg(windows)]
        let kudu_disk_repair_panel = kudu_disk_repair::KuduDiskRepairPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduDiskRepair::default()),
        );
        #[cfg(windows)]
        let kudu_storage_history_panel = storage_history::KuduStorageHistoryPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduStorageHistory::default()),
        );
        #[cfg(unix)]
        let kudu_storage_history_panel = storage_history::KuduStorageHistoryPanel::new(
            std::sync::Arc::new(app_platform_posix::PosixKuduStorageHistory::default()),
        );
        #[cfg(windows)]
        let kudu_file_shredder_panel = file_shredder::KuduFileShredderPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsKuduFileShredder::default()),
        );
        #[cfg(windows)]
        let kudu_downloads_review_panel = downloads_review::KuduDownloadsReviewPanel::new(
            std::sync::Arc::new(app_platform_windows::WindowsDownloadsReview::default()),
        );
        #[cfg(any(unix, windows))]
        let kudu_history_share_panel = kudu_history_share_panel::KuduHistorySharePanel::default();
        #[cfg(target_os = "macos")]
        let (
            menu_bar_settings,
            menu_bar_settings_notice,
            menu_bar_settings_error,
            menu_bar_settings_available,
        ) = match menu_bar_settings::load() {
            Ok((settings, notice)) => (settings, notice, None, true),
            Err(error) => (
                menu_bar_settings::MenuBarSettings::default(),
                None,
                Some(error),
                false,
            ),
        };
        #[cfg(target_os = "macos")]
        let (menu_bar_agent_sender, menu_bar_agent_receiver) = mpsc::channel();
        #[cfg(target_os = "macos")]
        let (main_app_login_item_sender, main_app_login_item_receiver) = mpsc::channel();
        #[cfg(target_os = "macos")]
        {
            std::thread::spawn(move || {
                let _ = main_app_login_item_sender
                    .send(service_management::main_app_login_item_status());
            });
            let should_start_agent = menu_bar_settings_available && menu_bar_settings.enabled;
            std::thread::spawn(move || {
                if let Err(error) = service_management::unregister_legacy_menu_bar_login_item() {
                    eprintln!(
                        "Could not migrate the previous ServiceManagement login item: {error}"
                    );
                }
                let result = if should_start_agent {
                    menu_bar_agent::set_enabled(true)
                } else {
                    if let Err(error) = menu_bar_agent::remove_legacy_local_agent() {
                        eprintln!("Could not migrate the previous menu bar login item: {error}");
                    }
                    menu_bar_agent::status()
                };
                let _ = menu_bar_agent_sender.send(result);
            });
        }
        #[cfg(windows)]
        let pending_legacy_kudu_autostart = preferences.pending_legacy_kudu_autostart.map(
            |enabled| {
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(startup::set_application_autostart(enabled));
                });
                receiver
            },
        );
        let mut app = Self {
            #[cfg(target_os = "macos")]
            macos_navigation: macos_navigation::MacosNavigation::default(),
            platform: Platform::detect(),
            theme,
            preferences,
            first_run_onboarding: onboarding::Onboarding::default(),
            pending_onboarding_autostart: None,
            #[cfg(windows)]
            pending_legacy_kudu_autostart,
            pending_cleaner_language_pack: None,
            cleaner_language_pack_started: false,
            preferences_error,
            migration_save_warning,
            page: Page::Overview,
            agent_catalog_panel: agent_catalog_ui::AgentCatalogPanel::default(),
            overview_mode: overview_ui::OverviewMode::Overview,
            windows_system_audit_panel,
            dashboard_counts: None,
            pending_dashboard_counts: None,
            search: String::new(),
            applications: Vec::new(),
            osxutility_update_panel: osxutility_update::OSXUtilityUpdatePanel::default(),
            application_scan_skipped: 0,
            application_collections_panel:
                application_collections_ui::ApplicationCollectionsPanel::default(),
            android_device_panel: android_device_panel::AndroidDevicePanel::new(),
            pending_scan: None,
            #[cfg(target_os = "macos")]
            sparkle_check_report: None,
            #[cfg(target_os = "macos")]
            pending_sparkle_check: None,
            #[cfg(target_os = "macos")]
            sparkle_check_activity_task: None,
            #[cfg(target_os = "macos")]
            sparkle_check_activity_language: None,
            #[cfg(target_os = "macos")]
            homebrew_cask_update_report: None,
            #[cfg(target_os = "macos")]
            pending_homebrew_cask_update: None,
            #[cfg(target_os = "macos")]
            homebrew_cask_activity_task: None,
            #[cfg(target_os = "macos")]
            homebrew_cask_activity_language: None,
            #[cfg(target_os = "macos")]
            app_store_update_report: None,
            #[cfg(target_os = "macos")]
            pending_app_store_update: None,
            #[cfg(target_os = "macos")]
            pending_sparkle_install: None,
            #[cfg(target_os = "macos")]
            sparkle_install_path: None,
            #[cfg(target_os = "macos")]
            sparkle_install_progress: None,
            #[cfg(target_os = "macos")]
            sparkle_install_activity_task: None,
            #[cfg(target_os = "macos")]
            sparkle_install_activity_stage: None,
            #[cfg(target_os = "macos")]
            sparkle_install_message: None,
            #[cfg(target_os = "macos")]
            sparkle_install_logs: Vec::new(),
            #[cfg(target_os = "macos")]
            sparkle_install_error: None,
            #[cfg(target_os = "macos")]
            pending_sparkle_recovery: Some(sparkle_recovery_receiver),
            #[cfg(target_os = "macos")]
            sparkle_recovery_messages: Vec::new(),
            #[cfg(target_os = "macos")]
            show_uninstall_history: false,
            #[cfg(target_os = "macos")]
            uninstall_history_panel: uninstall_history::UninstallHistoryPanel::default(),
            #[cfg(target_os = "macos")]
            show_mac_app_uninstall: false,
            #[cfg(target_os = "macos")]
            mac_app_uninstall_panel: macos_app_uninstall_ui::MacApplicationUninstallPanel::default(
            ),
            package_search: String::new(),
            package_source: if platform::macports_executable().is_some() {
                PackageSource::MacPorts
            } else {
                PackageSource::Homebrew
            },
            app_store_query: String::new(),
            app_store_tab: PackageTab::Search,
            mas_inventory: None,
            mas_loaded: false,
            mas_error: None,
            pending_mas: None,
            confirm_mas_operation: None,
            running_mas_operation: None,
            pending_mas_operation: None,
            mas_notice: None,
            app_store_results: Vec::new(),
            app_store_error: None,
            app_store_searched: false,
            pending_app_store: None,
            #[cfg(target_os = "macos")]
            repo_store_query: String::new(),
            #[cfg(target_os = "macos")]
            repo_store_results: Vec::new(),
            #[cfg(target_os = "macos")]
            repo_store_error: None,
            #[cfg(target_os = "macos")]
            repo_store_searched: false,
            #[cfg(target_os = "macos")]
            pending_repo_store_search: None,
            #[cfg(target_os = "macos")]
            pending_repo_store_prepare: None,
            #[cfg(target_os = "macos")]
            repo_store_candidate: None,
            #[cfg(target_os = "macos")]
            repo_store_review_open: false,
            #[cfg(target_os = "macos")]
            repo_store_notice: None,
            #[cfg(target_os = "macos")]
            pending_repo_store_install: None,
            #[cfg(target_os = "macos")]
            repo_store_install_cancel: None,
            #[cfg(target_os = "macos")]
            repo_store_install_task: None,
            #[cfg(target_os = "macos")]
            repo_store_install_progress: None,
            #[cfg(target_os = "macos")]
            repo_store_install_logs: Vec::new(),
            #[cfg(target_os = "macos")]
            macports_credentials_panel:
                macports_credentials_panel::MacPortsCredentialsPanel::default(),
            package_tab: PackageTab::Installed,
            catalog_query: String::new(),
            catalog_results: Vec::new(),
            catalog_error: None,
            pending_catalog: None,
            ports: Vec::new(),
            ports_loaded: false,
            ports_error: None,
            update_error: None,
            pending_ports: None,
            confirm_operation: None,
            running_operation: None,
            pending_operation: None,
            install_queue,
            install_queue_notice,
            install_queue_error,
            confirm_install_queue: false,
            running_install_queue: false,
            confirm_port_batch: None,
            running_port_batch: None,
            pending_port_batch: None,
            confirm_port_selfupdate: false,
            pending_port_selfupdate: None,
            show_port_source: false,
            port_source_loaded: false,
            port_source: None,
            port_source_input: String::new(),
            port_source_preview: None,
            port_source_error: None,
            port_source_notice: None,
            pending_port_source: None,
            pending_port_source_apply: None,
            confirm_port_source_apply: false,
            operation_notice: None,
            brew_packages: Vec::new(),
            brew_selected_packages: BTreeSet::new(),
            brew_remove_cask_leftovers: false,
            brew_loaded: false,
            brew_filter: String::new(),
            brew_tab: PackageTab::Installed,
            brew_query: String::new(),
            brew_searched: false,
            brew_results: Vec::new(),
            brew_search_error: None,
            pending_brew_search: None,
            brew_error: None,
            pending_brew: None,
            pending_brew_prepare: None,
            confirm_brew_operation: None,
            running_brew_operation: None,
            pending_brew_operation: None,
            brew_operation_activity_task: None,
            brew_operation_activity_language: None,
            confirm_brew_batch: None,
            running_brew_batch: None,
            pending_brew_batch: None,
            confirm_brew_uninstall: None,
            running_brew_uninstall: None,
            pending_brew_uninstall: None,
            confirm_brew_update: false,
            pending_brew_update: None,
            pending_brew_output: None,
            brew_update_activity_task: None,
            brew_update_activity_language: None,
            brew_notice: None,
            linux_inventory: None,
            linux_filter: String::new(),
            linux_tab: PackageTab::Installed,
            linux_query: String::new(),
            linux_results: Vec::new(),
            linux_search_error: None,
            linux_searched: false,
            pending_linux_search: None,
            linux_loaded: false,
            linux_error: None,
            pending_linux_packages: None,
            confirm_linux_operation: None,
            running_linux_operation: None,
            pending_linux_operation: None,
            linux_operation_notice: None,
            windows_updates: None,
            windows_package_view: WindowsPackageView::PackageManager,
            windows_software_updater_panel,
            windows_software_update_history_receiver: None,
            windows_software_update_history_error: None,
            windows_updates_loaded: false,
            confirm_windows_scan: false,
            windows_filter: String::new(),
            windows_updates_error: None,
            pending_windows_updates: None,
            windows_install_id: String::new(),
            windows_install_manager:
                app_core::kudu_software_updater::SoftwarePackageManager::WinGet,
            confirm_windows_update: None,
            running_windows_update: None,
            pending_windows_update: None,
            confirm_windows_package_action: None,
            running_windows_package_action: None,
            pending_windows_package_action: None,
            windows_update_notice: None,
            windows_firewall_audit_panel,
            windows_cve_scanner_panel,
            windows_app_privacy_panel,
            windows_privacy_settings_panel,
            #[cfg(windows)]
            windows_kudu_cloud_agent,
            #[cfg(windows)]
            windows_kudu_cloud_panel,
            #[cfg(windows)]
            windows_kudu_threat_monitor_panel,
            #[cfg(windows)]
            windows_kudu_breach_monitor_panel,
            #[cfg(windows)]
            kudu_malware_quarantine_panel,
            #[cfg(windows)]
            kudu_malware_quarantine_error,
            #[cfg(unix)]
            posix_kudu_malware_panel,
            #[cfg(windows)]
            windows_uninstaller_panel: windows_uninstaller::KuduUninstallerPanel::new(
                activity_task_handle.clone(),
            ),
            #[cfg(windows)]
            kudu_context_menu_panel,
            #[cfg(any(windows, unix))]
            kudu_settings_panel,
            #[cfg(windows)]
            windows_association_restore_panel,
            #[cfg(windows)]
            windows_activation_panel,
            #[cfg(windows)]
            kudu_service_manager_panel,
            #[cfg(windows)]
            kudu_recovery_panel,
            #[cfg(windows)]
            kudu_driver_manager_panel,
            #[cfg(windows)]
            kudu_debloater_panel,
            #[cfg(windows)]
            win11_debloat_panel,
            #[cfg(windows)]
            win11_upgrade_compatibility_panel,
            #[cfg(windows)]
            compute_sharing_panel,
            #[cfg(windows)]
            user_data_migration_panel,
            #[cfg(windows)]
            software_move_panel,
            scan_path: String::new(),
            cleanup_path: cleanup::default_scan_path(),
            duplicate_scan_roots: {
                let path = cleanup::default_scan_path();
                if cfg!(windows) || path.is_empty() {
                    Vec::new()
                } else {
                    vec![std::path::PathBuf::from(path)]
                }
            },
            cleanup_tab: cleanup_ui::CleanupTab::LargeFiles,
            cleanup_path_action_notice: None,
            #[cfg(windows)]
            stale_uninstall_panel,
            #[cfg(windows)]
            full_disk_large_files_panel: cleanup_ui::FullDiskLargeFilesPanel::default(),
            #[cfg(windows)]
            app_space,
            #[cfg(any(unix, windows))]
            kudu_privacy_traces_panel,
            #[cfg(windows)]
            windows_clear_panel,
            #[cfg(windows)]
            ccleaner_rule_estimate_panel,
            #[cfg(windows)]
            ccleaner_rule_manager_panel,
            #[cfg(windows)]
            ccleaner_rule_execution_panel,
            #[cfg(windows)]
            ccleaner_rule_estimate_tab_active: false,
            #[cfg(windows)]
            ccleaner_rule_store_panel,
            #[cfg(windows)]
            ccleaner_rule_store_tab_active: false,
            #[cfg(windows)]
            ccleaner_config_directory_error: None,
            #[cfg(windows)]
            ccleaner_config_directory_changed: false,
            #[cfg(windows)]
            ccleaner_config_directory_locator_update_failed: false,
            #[cfg(windows)]
            ccleaner_config_directory_read_failed: false,
            #[cfg(windows)]
            legacy_ccleaner_config_migration_panel,
            #[cfg(windows)]
            ccleaner_space_usage_panel,
            #[cfg(windows)]
            ccleaner_space_usage_tab_active: false,
            #[cfg(windows)]
            ccleaner_download_organizer_panel,
            #[cfg(windows)]
            ccleaner_download_organizer_tab_active: false,
            #[cfg(windows)]
            ccleaner_softlink_panel,
            #[cfg(windows)]
            ccleaner_softlink_tab_active: false,
            #[cfg(windows)]
            ccleaner_cache_migration_panel,
            #[cfg(windows)]
            just_clean_c_drive_panel,
            #[cfg(windows)]
            just_clean_c_drive_tab_active: false,
            #[cfg(windows)]
            kudu_leftovers_panel,
            #[cfg(windows)]
            kudu_leftovers_tab_active: false,
            #[cfg(any(unix, windows))]
            kudu_cleanup_receipts,
            #[cfg(unix)]
            posix_system_cleanup_panel,
            #[cfg(windows)]
            kudu_invalid_shortcuts_panel,
            #[cfg(windows)]
            kudu_network_cleanup_panel,
            #[cfg(windows)]
            kudu_registry_cleaner_panel,
            #[cfg(windows)]
            kudu_disk_analyzer_panel,
            #[cfg(windows)]
            kudu_disk_maintenance_panel,
            #[cfg(windows)]
            kudu_disk_repair_panel,
            #[cfg(any(unix, windows))]
            kudu_storage_history_panel,
            #[cfg(windows)]
            kudu_file_shredder_panel,
            #[cfg(windows)]
            kudu_downloads_review_panel,
            #[cfg(any(unix, windows))]
            kudu_history_share_panel,
            #[cfg(windows)]
            scheduled_cleanup_panel: scheduled_cleanup_ui::ScheduledCleanupPanel::new(
                activity_task_handle.clone(),
            ),
            #[cfg(any(windows, unix))]
            kudu_schedules_panel,
            #[cfg(windows)]
            kudu_schedule_runner,
            #[cfg(windows)]
            kudu_schedule_runtime,
            #[cfg(unix)]
            posix_kudu_schedule_runner,
            #[cfg(unix)]
            posix_kudu_schedule_runtime,
            #[cfg(any(windows, unix))]
            kudu_schedule_host_busy,
            #[cfg(any(windows, unix))]
            kudu_schedule_host_generation,
            #[cfg(windows)]
            kudu_game_mode_panel,
            #[cfg(target_os = "macos")]
            macos_cache_panel: macos_cache::MacOsCachePanel::default(),
            skip_optional_large_files: true,
            cleanup_minimum_mb: "100".to_owned(),
            cleanup_report: None,
            cleanup_error: None,
            pending_cleanup_scan: None,
            large_file_scan_progress: None,
            large_file_scan_cancel: None,
            large_file_activity: None,
            large_file_disk_profile: None,
            pending_large_file_profile_refresh: None,
            large_file_profile_error: None,
            confirm_large_file_trash: None,
            pending_large_file_trash: None,
            pending_cleanup_action_context: None,
            large_file_trash_notice: None,
            duplicate_minimum_mb: "1".to_owned(),
            duplicate_report: None,
            duplicate_error: None,
            pending_duplicate_scan: None,
            duplicate_scan_progress: None,
            duplicate_scan_cancel: None,
            duplicate_activity: None,
            confirm_duplicate_trash: None,
            pending_duplicate_trash: None,
            duplicate_trash_notice: None,
            empty_folder_report: None,
            empty_folder_error: None,
            pending_empty_folder_scan: None,
            empty_folder_scan_progress: None,
            empty_folder_scan_cancel: None,
            confirm_empty_folder_trash: None,
            pending_empty_folder_trash: None,
            empty_folder_activity: None,
            empty_folder_trash_notice: None,
            orphan_report: None,
            orphan_error: None,
            pending_orphan_scan: None,
            confirm_orphan_trash: None,
            pending_orphan_trash: None,
            orphan_trash_notice: None,
            screenshot_displays: Vec::new(),
            screenshot_displays_loaded: false,
            selected_screenshot_display: None,
            pending_screenshot_displays: None,
            pending_screenshot_capture: None,
            pending_screenshot_clipboard_load: None,
            screenshot_frame: None,
            screenshot_texture: None,
            screenshot_crop: None,
            screenshot_drag_start: None,
            screenshot_tool: screenshots_annotations::Tool::Select,
            screenshot_ink_index: 0,
            screenshot_stroke_width: 4.0,
            screenshot_annotations: Vec::new(),
            screenshot_draft: None,
            screenshot_undo: Vec::new(),
            screenshot_redo: Vec::new(),
            pending_screenshot_save: None,
            pending_screenshot_clipboard_copy: None,
            pending_screenshot_pin: None,
            screenshot_pinned_texture: None,
            pending_screenshot_ocr: None,
            screenshot_ocr_text: None,
            screenshot_notice: None,
            monitor_snapshot: None,
            monitor_snapshot_at: None,
            monitor_cpu_history: std::collections::VecDeque::new(),
            monitor_error: None,
            monitor_loaded: false,
            monitor_auto_refresh: true,
            monitor_process_sort: monitoring::ProcessSort::Memory,
            monitor_last_refresh: None,
            pending_monitoring: None,
            #[cfg(any(windows, unix))]
            kudu_performance_diagnostics_panel,
            #[cfg(any(windows, unix))]
            kudu_performance_diagnostics_error,
            #[cfg(windows)]
            windows_kudu_performance_panel:
                windows_kudu_performance_panel::WindowsKuduPerformancePanel::default(),
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray: None,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray_error: None,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray_window_hidden: false,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray_initial_state_applied: false,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray_notice_shown: false,
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            application_tray_exit_requested: false,
            #[cfg(windows)]
            process_management_panel: process_management_ui::ProcessManagementPanel::new(
                activity_task_handle.clone(),
                std::sync::Arc::new(app_platform_windows::WindowsProcessProvider),
                std::sync::Arc::new(app_platform_windows::WindowsOpenResourceSearcher),
                std::sync::Arc::new(
                    app_platform_windows::WindowsHighResourceProcessScanner::default(),
                ),
                std::sync::Arc::new(app_platform_windows::WindowsProcessRemediationProvider),
            ),
            #[cfg(target_os = "macos")]
            menu_bar_tray_attempted: false,
            #[cfg(target_os = "macos")]
            menu_bar_tray: None,
            #[cfg(target_os = "macos")]
            menu_bar_tray_error: None,
            #[cfg(target_os = "macos")]
            menu_bar_settings,
            #[cfg(target_os = "macos")]
            menu_bar_settings_notice,
            #[cfg(target_os = "macos")]
            menu_bar_settings_error,
            #[cfg(target_os = "macos")]
            menu_bar_settings_available,
            #[cfg(target_os = "macos")]
            menu_bar_agent_status: None,
            #[cfg(target_os = "macos")]
            pending_menu_bar_agent: Some(menu_bar_agent_receiver),
            #[cfg(target_os = "macos")]
            menu_bar_agent_error: None,
            #[cfg(target_os = "macos")]
            main_app_login_item_status: None,
            #[cfg(target_os = "macos")]
            pending_main_app_login_item: Some(main_app_login_item_receiver),
            #[cfg(target_os = "macos")]
            main_app_login_item_error: None,
            #[cfg(target_os = "macos")]
            main_app_login_item_changing: false,
            #[cfg(target_os = "macos")]
            menu_bar_agent_start_after_check: false,
            #[cfg(target_os = "macos")]
            desktop_overlay_configured_macos: false,
            confirm_process_termination: None,
            process_termination_target: None,
            pending_process_termination: None,
            process_notice: None,
            automation: memory_automation::State::default(),
            activity_task_center,
            activity_task_handle,
            activity_task_category_filter: None,
            automation_last_saved: std::time::Instant::now(),
            automation_notice: None,
            automation_process_name: String::new(),
            confirm_auto_purge: false,
            confirm_manual_purge: false,
            pending_memory_purge: None,
            memory_purge_notice: None,
            startup_report: None,
            pending_startup_scan: None,
            startup_scan_attempted: false,
            startup_boot_trace: None,
            pending_startup_boot_trace: None,
            startup_boot_trace_attempted: false,
            pending_startup_action: None,
            startup_action_context: None,
            startup_confirmation: None,
            ccleaner_autostart_confirmation_open: false,
            startup_error: None,
            startup_boot_trace_error: None,
            startup_message: None,
            startup_search: String::new(),
            startup_source: None,
            startup_shown: 100,
            linux_startup_report: None,
            pending_linux_startup_scan: None,
            linux_startup_scan_attempted: false,
            pending_linux_startup_action: None,
            linux_startup_action_context: None,
            linux_startup_confirmation: None,
            linux_startup_error: None,
            linux_startup_message: None,
            linux_startup_search: String::new(),
            linux_startup_shown: 100,
            mac_startup_report: None,
            pending_mac_startup_scan: None,
            mac_startup_scan_attempted: false,
            pending_mac_startup_action: None,
            mac_startup_action_context: None,
            mac_startup_confirmation: None,
            mac_startup_error: None,
            mac_startup_message: None,
            mac_startup_search: String::new(),
            mac_startup_shown: 100,
            scan_report: None,
            defender_status: None,
            defender_loaded: false,
            pending_defender_status: None,
            defender_operations: defender_ui::Operations::default(),
            yara_operations: yara_ui::Operations::default(),
            definition_update_operations: definition_update_ui::Operations::default(),
            combined_scan_operations: combined_scan_ui::Operations::default(),
            rootkit_operations: rootkit_ui::Operations::default(),
            engine_settings_operations: engine_settings_ui::Operations::default(),
            scan_error: None,
            pending_security_scan: None,
            security_scan_target: None,
            security_scan_scheduled: false,
            pending_quarantine: None,
            confirm_quarantine: None,
            quarantine_notice: None,
            signature_update: None,
            signature_update_error: None,
            pending_signature_update: None,
            malware_marker_report: None,
            malware_marker_error: None,
            pending_malware_marker_scan: None,
            process_visibility_report: None,
            process_visibility_error: None,
            pending_process_visibility_scan: None,
            network_process_report: None,
            network_process_error: None,
            pending_network_process_scan: None,
            permission_audit_report: None,
            permission_audit_error: None,
            pending_permission_audit: None,
            #[cfg(target_os = "macos")]
            macos_firewall_panel: macos_firewall_panel::MacosFirewallPanel::default(),
            machunt_audit_report: None,
            machunt_audit_error: None,
            machunt_export_succeeded: None,
            pending_machunt_audit: None,
            machunt_deep_log_enabled: false,
            launch_item_report: None,
            launch_item_audit_error: None,
            pending_launch_item_audit: None,
            composite_security_report: None,
            composite_security_error: None,
            pending_composite_security_scan: None,
            composite_security_scheduled: false,
            community_signature_update: None,
            community_signature_update_error: None,
            pending_community_signature_update: None,
            hosts_preview: None,
            pending_hosts_preview: None,
            hosts_preview_task: None,
            hosts_integrity_report: None,
            hosts_integrity_error: None,
            pending_hosts_integrity: None,
            hosts_integrity_task: None,
            pending_hosts_apply: None,
            hosts_apply_task: None,
            hosts_notice: None,
            confirm_hosts_apply: false,
            archive_path: String::new(),
            archive_password: zeroize::Zeroizing::new(String::new()),
            #[cfg(target_os = "macos")]
            archive_default_handler: None,
            #[cfg(target_os = "macos")]
            archive_default_handler_report: None,
            #[cfg(target_os = "macos")]
            open_finder_archive_when_idle: false,
            archive_preview: None,
            pending_archive_preview: None,
            archive_preview_task: None,
            pending_archive_extract: None,
            archive_extract_progress: None,
            archive_extract_cancel: None,
            archive_extract_task: None,
            archive_notice: None,
            confirm_archive_extract: false,
            archive_tab: archives_ui::ArchiveTab::Extract,
            compression_path: String::new(),
            compression_inputs: Vec::new(),
            compression_format: archives::CompressionFormat::Zip,
            compression_preview: None,
            pending_compression_preview: None,
            compression_preview_task: None,
            pending_compression: None,
            compression_progress: None,
            compression_cancel: None,
            compression_task: None,
            compression_notice: None,
            confirm_compression: false,
            download_directory: downloads::default_download_directory()
                .to_string_lossy()
                .into_owned(),
            download_link: String::new(),
            download_torrent_path: String::new(),
            download_engine: None,
            download_tasks: Vec::new(),
            download_error: None,
            download_notice: None,
            download_events: Vec::new(),
            download_last_refresh: None,
            pending_download_start: None,
            pending_download_refresh: None,
            download_tracker: downloads::DownloadTracker::default(),
            pending_download_operation: None,
            confirm_download_remove: None,
        };
        let scan_default = app.engine_settings_operations.scan_default();
        app.combined_scan_operations
            .apply_scan_default(scan_default);
        match memory_automation::load() {
            Ok(state) => app.automation = state,
            Err(error) => app.automation_notice = Some(error),
        }
        app.refresh_applications();
        app
    }

    fn refresh_applications(&mut self) {
        #[cfg(target_os = "macos")]
        if self.pending_repo_store_install.is_some() {
            return;
        }
        if self.pending_scan.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            if self.pending_sparkle_check.is_some()
                || self.pending_homebrew_cask_update.is_some()
                || self.pending_app_store_update.is_some()
                || self.pending_sparkle_install.is_some()
                || self.pending_sparkle_recovery.is_some()
            {
                return;
            }
            self.sparkle_check_report = None;
            self.app_store_update_report = None;
        }
        let (sender, receiver) = mpsc::channel();
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_applications_scan"),
            language::text(language_id, "nav_applications"),
        );
        task.progress(
            language::text(language_id, "activity_task_applications_scan_stage"),
            None,
            None,
            "",
        );
        std::thread::spawn(move || {
            let report = applications::scan();
            let summary = language::text_with_values(
                language_id,
                "activity_task_applications_scan_result",
                &[
                    ("count", report.applications.len().to_string()),
                    ("skipped", report.skipped.to_string()),
                ],
            );
            task.finish(
                if report.skipped == 0 {
                    app_core::status::OperationStatus::Success
                } else {
                    app_core::status::OperationStatus::Partial
                },
                summary,
            );
            let _ = sender.send(report);
        });
        self.pending_scan = Some(receiver);
    }

    fn homebrew_cask_update_busy(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.pending_homebrew_cask_update.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    #[cfg(target_os = "macos")]
    fn check_sparkle_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_sparkle_update_check();
    }

    #[cfg(target_os = "macos")]
    fn start_sparkle_update_check(&mut self) {
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_sparkle_check"),
            language::text(language_id, "nav_applications"),
        );
        activity.progress(
            language::text(language_id, "activity_task_sparkle_check_stage"),
            None,
            None,
            "",
        );
        let applications = self.applications.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(sparkle_updates::check(&applications));
        });
        self.sparkle_check_report = None;
        self.sparkle_check_activity_task = Some(activity);
        self.sparkle_check_activity_language = Some(language_id);
        self.pending_sparkle_check = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn finish_sparkle_check_activity(&mut self, report: &sparkle_updates::SparkleCheckReport) {
        let successful = report.checked.saturating_sub(report.failed);
        let status = if report.failed == 0 && report.skipped == 0 {
            app_core::status::OperationStatus::Success
        } else if successful > 0 || (report.failed == 0 && report.skipped > 0) {
            app_core::status::OperationStatus::Partial
        } else {
            app_core::status::OperationStatus::Failure
        };
        let summary = language::text_with_values(
            self.sparkle_check_activity_language
                .unwrap_or(self.preferences.language),
            "activity_task_sparkle_check_result",
            &[
                ("checked", report.checked.to_string()),
                ("updates", report.updates.len().to_string()),
                ("current", report.current.to_string()),
                ("errors", report.failed.to_string()),
                ("skipped", report.skipped.to_string()),
            ],
        );
        if let Some(task) = &mut self.sparkle_check_activity_task {
            task.finish(status, summary);
        }
        crate::operation_log::record(&format!(
            "[Applications] Sparkle update check: {} checked, {} updates, {} failed, {} skipped",
            report.checked,
            report.updates.len(),
            report.failed,
            report.skipped
        ));
        self.sparkle_check_activity_task = None;
        self.sparkle_check_activity_language = None;
    }

    #[cfg(target_os = "macos")]
    fn check_homebrew_cask_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_homebrew_cask_update_check();
    }

    #[cfg(target_os = "macos")]
    fn start_homebrew_cask_update_check(&mut self) {
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_homebrew_cask_check"),
            language::text(language_id, "nav_applications"),
        );
        activity.progress(
            language::text(language_id, "activity_task_homebrew_cask_check_stage"),
            None,
            None,
            "",
        );
        let applications = self.applications.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(homebrew_cask_updates::check(&applications));
        });
        self.homebrew_cask_update_report = None;
        self.homebrew_cask_activity_task = Some(activity);
        self.homebrew_cask_activity_language = Some(language_id);
        self.pending_homebrew_cask_update = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn check_app_store_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_app_store_update_check();
    }

    #[cfg(target_os = "macos")]
    fn start_app_store_update_check(&mut self) {
        let applications = self.applications.clone();
        let region = self.preferences.app_store_region;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let report = app_store_updates::check(&applications, region);
            crate::operation_log::record(&format!(
                "[Applications] App Store update check: {} checked, {} updates, {} failed, {} skipped",
                report.checked,
                report.updates.len(),
                report.failed,
                report.skipped
            ));
            let _ = sender.send(report);
        });
        self.app_store_update_report = None;
        self.pending_app_store_update = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn check_all_application_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        let applications = self.applications.clone();
        if applications.is_empty() {
            self.sparkle_check_report = None;
            self.homebrew_cask_update_report = None;
            self.app_store_update_report = None;
            return;
        }
        if applications
            .iter()
            .any(|application| application.sparkle_feed_url.is_some())
        {
            self.start_sparkle_update_check();
        } else {
            self.sparkle_check_report = None;
        }
        if crate::platform::homebrew_executable().is_some() {
            self.start_homebrew_cask_update_check();
        } else {
            self.homebrew_cask_update_report = None;
        }
        if applications
            .iter()
            .any(|application| application.has_app_store_receipt)
        {
            self.start_app_store_update_check();
        } else {
            self.app_store_update_report = None;
        }
    }

    #[cfg(target_os = "macos")]
    fn finish_homebrew_cask_activity(&mut self, report: &homebrew_cask_updates::CaskUpdateReport) {
        let status = if report.failed == 0 {
            app_core::status::OperationStatus::Success
        } else if report.checked > 0 {
            app_core::status::OperationStatus::Partial
        } else {
            app_core::status::OperationStatus::Failure
        };
        let summary = language::text_with_values(
            self.homebrew_cask_activity_language
                .unwrap_or(self.preferences.language),
            "activity_task_homebrew_cask_check_result",
            &[
                ("checked", report.checked.to_string()),
                ("updates", report.updates.len().to_string()),
                ("errors", report.failed.to_string()),
            ],
        );
        if let Some(task) = &mut self.homebrew_cask_activity_task {
            task.finish(status, summary);
        }
        crate::operation_log::record(&format!(
            "[Applications] Homebrew Cask update check: {} matched, {} updates, {} failed",
            report.checked,
            report.updates.len(),
            report.failed
        ));
        self.homebrew_cask_activity_task = None;
        self.homebrew_cask_activity_language = None;
    }

    #[cfg(target_os = "macos")]
    fn sparkle_update_busy(&self) -> bool {
        self.pending_repo_store_install.is_some()
            || self.pending_scan.is_some()
            || self.pending_sparkle_check.is_some()
            || self.pending_homebrew_cask_update.is_some()
            || self.pending_app_store_update.is_some()
            || self.pending_sparkle_install.is_some()
            || self.pending_sparkle_recovery.is_some()
            || self.pending_mas_operation.is_some()
            || self.pending_operation.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
            || self.running_install_queue
            || self.running_mas_operation.is_some()
            || self.running_operation.is_some()
            || self.running_port_batch.is_some()
            || self.running_brew_operation.is_some()
            || self.running_brew_batch.is_some()
            || self.running_brew_uninstall.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.pending_brew_update.is_some()
            || self.pending_brew_prepare.is_some()
            || self.cleanup_busy()
            || self.security_operation_running()
            || self.windows_software_operations_busy()
    }

    #[cfg(target_os = "macos")]
    fn install_sparkle_update(&mut self, update: sparkle_updates::SparkleUpdate) {
        if self.sparkle_update_busy() {
            return;
        }
        if !sparkle_installer::can_install(&update.app, &update) {
            self.sparkle_install_error = Some(format!(
                "{} has no supported signed archive; use its vendor update page.",
                update.name
            ));
            return;
        }
        let language_id = self.preferences.language;
        let activity_stage =
            language::text(language_id, "activity_task_sparkle_update_stage").to_owned();
        let mut activity_task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_sparkle_update"),
            language::text(language_id, "nav_applications"),
        );
        activity_task.progress(activity_stage.clone(), Some(0), Some(100), "");
        let install_path = update.app.location.clone();
        let (sender, receiver) = mpsc::channel();
        let worker_sender = sender.clone();
        std::thread::spawn(move || {
            let result = sparkle_installer::install(&update.app, &update, &worker_sender);
            match &result {
                Ok(()) => crate::operation_log::record(&format!(
                    "[Applications] Sparkle update installed for {}",
                    update.name
                )),
                Err(error) => crate::operation_log::record(&format!(
                    "[Applications] Sparkle update failed for {}: {error}",
                    update.name
                )),
            }
            let _ = worker_sender.send(sparkle_installer::InstallEvent::Finished(result));
        });
        self.sparkle_install_path = Some(install_path);
        self.sparkle_install_progress = Some(0);
        self.sparkle_install_activity_task = Some(activity_task);
        self.sparkle_install_activity_stage = Some(activity_stage);
        self.sparkle_install_message = Some("Preparing signed update…".to_owned());
        self.sparkle_install_logs.clear();
        self.sparkle_install_error = None;
        self.pending_sparkle_install = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn poll_sparkle_install(&mut self, context: &egui::Context) {
        loop {
            let result = self
                .pending_sparkle_install
                .as_ref()
                .map(Receiver::try_recv);
            match result {
                Some(Ok(sparkle_installer::InstallEvent::Progress(progress))) => {
                    self.sparkle_install_progress = progress;
                    if let (Some(task), Some(stage)) = (
                        self.sparkle_install_activity_task.as_mut(),
                        self.sparkle_install_activity_stage.as_deref(),
                    ) {
                        task.progress(stage, progress.map(u64::from), progress.map(|_| 100), "");
                    }
                }
                Some(Ok(sparkle_installer::InstallEvent::Log(message))) => {
                    self.sparkle_install_message = Some(message);
                    if self.sparkle_install_logs.len() >= 30 {
                        self.sparkle_install_logs.remove(0);
                    }
                    if let Some(message) = &self.sparkle_install_message {
                        self.sparkle_install_logs.push(message.clone());
                    }
                }
                Some(Ok(sparkle_installer::InstallEvent::Finished(result))) => {
                    self.pending_sparkle_install = None;
                    let succeeded = result.is_ok();
                    self.sparkle_install_progress = succeeded.then_some(100);
                    self.sparkle_install_message = Some(if succeeded {
                        "Update installed. Refreshing applications…".to_owned()
                    } else {
                        "Update installation failed.".to_owned()
                    });
                    self.sparkle_install_error = result.err();
                    if let Some(task) = &mut self.sparkle_install_activity_task {
                        let (status, summary_key) = if succeeded {
                            (
                                app_core::status::OperationStatus::Success,
                                "activity_task_sparkle_update_success",
                            )
                        } else {
                            (
                                app_core::status::OperationStatus::Failure,
                                "activity_task_sparkle_update_failure",
                            )
                        };
                        task.finish(
                            status,
                            language::text(self.preferences.language, summary_key),
                        );
                    }
                    self.sparkle_install_activity_task = None;
                    self.sparkle_install_activity_stage = None;
                    if self.sparkle_install_error.is_none() {
                        self.refresh_applications();
                    }
                    break;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.pending_sparkle_install = None;
                    self.sparkle_install_error =
                        Some("Sparkle update worker stopped unexpectedly.".to_owned());
                    self.sparkle_install_message = Some("Update installation failed.".to_owned());
                    if let Some(task) = &mut self.sparkle_install_activity_task {
                        task.finish(
                            app_core::status::OperationStatus::Failure,
                            language::text(
                                self.preferences.language,
                                "activity_task_sparkle_update_failure",
                            ),
                        );
                    }
                    self.sparkle_install_activity_task = None;
                    self.sparkle_install_activity_stage = None;
                    break;
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                    break;
                }
                None => break,
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn poll_sparkle_recovery(&mut self, context: &egui::Context) {
        let result = self
            .pending_sparkle_recovery
            .as_ref()
            .map(Receiver::try_recv);
        match result {
            Some(Ok(messages)) => {
                self.sparkle_recovery_messages = messages;
                self.pending_sparkle_recovery = None;
                self.refresh_applications();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.sparkle_recovery_messages =
                    vec!["Interrupted update recovery stopped unexpectedly.".to_owned()];
                self.pending_sparkle_recovery = None;
                self.refresh_applications();
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
    }

    fn start_large_file_scan(&mut self) {
        if self.cleanup_busy() || self.pending_large_file_profile_refresh.is_some() {
            return;
        }
        let cancellation = archives::CancellationToken::default();
        self.large_file_activity = Some(self.activity_task_handle.begin_cancellable(
            language::text(self.preferences.language, "cleanup_scan_large_files"),
            language::text(self.preferences.language, "nav_cleanup"),
            cancellation.clone(),
        ));
        let path = self.cleanup_path.clone();
        let minimum_mb = self.cleanup_minimum_mb.clone();
        let skip_optional_files = self.skip_optional_large_files;
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = cleanup::scan_with_progress(
                &path,
                &minimum_mb,
                skip_optional_files,
                &worker_cancellation,
                &|progress| {
                    let _ = progress_sender.send(progress);
                },
            );
            let _ = sender.send(result);
        });
        self.cleanup_report = None;
        self.cleanup_error = None;
        self.large_file_disk_profile = None;
        self.large_file_profile_error = None;
        self.confirm_large_file_trash = None;
        self.pending_cleanup_scan = Some(receiver);
        self.large_file_scan_progress = Some(progress_receiver);
        self.large_file_scan_cancel = Some(cancellation);
    }

    fn report_large_file_scan_progress(&mut self, progress: cleanup::LargeFileScanProgress) {
        let language = self.preferences.language;
        let Some(activity) = self.large_file_activity.as_mut() else {
            return;
        };
        activity.progress(
            language::text(language, "cleanup_activity_large_file_scan_stage"),
            Some(progress.completed),
            None,
            language::text_with_values(
                language,
                "cleanup_activity_large_file_scan_progress",
                &[("count", progress.completed.to_string())],
            ),
        );
    }

    fn finish_large_file_activity(
        &mut self,
        status: app_core::status::OperationStatus,
        summary: String,
    ) {
        if let Some(mut activity) = self.large_file_activity.take() {
            activity.finish(status, summary);
        }
    }

    fn start_large_file_trash(&mut self, file: cleanup::LargeFile) {
        if self.cleanup_busy() {
            return;
        }
        let Some(root) = self
            .cleanup_report
            .as_ref()
            .map(|report| report.root.clone())
        else {
            return;
        };
        self.pending_cleanup_action_context = Some((
            "Move Large File to Trash".to_owned(),
            file.path.display().to_string(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(cleanup::move_large_file_to_trash(&root, &file));
        });
        self.large_file_trash_notice = None;
        self.pending_large_file_trash = Some(receiver);
    }

    fn refresh_monitoring(&mut self) {
        if self.pending_monitoring.is_some() {
            return;
        }
        self.monitor_loaded = true;
        self.monitor_error = None;
        self.monitor_last_refresh = Some(std::time::Instant::now());
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(monitoring::sample());
        });
        self.pending_monitoring = Some(receiver);
    }

    fn refresh_dashboard_counts(&mut self) {
        if self.pending_dashboard_counts.is_some() {
            return;
        }
        #[cfg(windows)]
        let history_provider: Option<
            std::sync::Arc<dyn app_core::kudu_history::KuduScanHistoryStore>,
        > = Some(self.app_space.history_provider());
        #[cfg(unix)]
        let history_provider: Option<
            std::sync::Arc<dyn app_core::kudu_history::KuduScanHistoryStore>,
        > = Some(std::sync::Arc::new(
            app_platform_posix::PosixKuduScanHistory::default(),
        ));
        #[cfg(not(any(windows, unix)))]
        let history_provider = None;

        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(kudu_dashboard_counts::collect(history_provider));
        });
        self.pending_dashboard_counts = Some(receiver);
    }

    fn poll_dashboard_counts(&mut self, context: &egui::Context) {
        let result = self
            .pending_dashboard_counts
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match result {
            Some(Ok(counts)) => {
                self.dashboard_counts = Some(counts);
                self.pending_dashboard_counts = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.dashboard_counts = Some(kudu_dashboard_counts::DashboardCounts::default());
                self.pending_dashboard_counts = None;
            }
            None => {}
        }
    }

    #[cfg(target_os = "macos")]
    fn update_menu_bar_tray(&mut self, context: &egui::Context) {
        self.update_main_app_login_item(context);
        if let Some(receiver) = &self.pending_menu_bar_agent {
            match receiver.try_recv() {
                Ok(Ok(status)) => {
                    self.menu_bar_agent_status = Some(status);
                    self.menu_bar_agent_error = None;
                    self.pending_menu_bar_agent = None;
                }
                Ok(Err(error)) => {
                    self.menu_bar_agent_error = Some(error);
                    self.pending_menu_bar_agent = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.menu_bar_agent_error =
                        Some("Menu bar login item operation stopped unexpectedly.".to_owned());
                    self.pending_menu_bar_agent = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
            }
        }
        if self.pending_menu_bar_agent.is_none() && self.menu_bar_agent_start_after_check {
            self.menu_bar_agent_start_after_check = false;
            if self.menu_bar_settings.enabled
                && !self
                    .menu_bar_agent_status
                    .is_some_and(|status| status.installed && !status.stale)
            {
                self.queue_menu_bar_agent_change(true);
            }
        }
        if self
            .menu_bar_agent_status
            .is_some_and(|status| status.loaded && !status.stale)
        {
            self.menu_bar_tray.take();
            self.menu_bar_tray_attempted = false;
            return;
        }
        if !self.menu_bar_tray_attempted {
            self.menu_bar_tray_attempted = true;
            match menu_bar_tray::MenuBarTray::install(self.preferences.language) {
                Ok(tray) => self.menu_bar_tray = Some(tray),
                Err(error) => self.menu_bar_tray_error = Some(error),
            }
        }

        let tray_update = if let Some(tray) = self.menu_bar_tray.as_mut() {
            tray.update(
                self.monitor_snapshot.as_ref(),
                &self.menu_bar_settings,
                self.monitor_auto_refresh,
                self.preferences.language,
                self.pending_memory_purge.is_some(),
                self.memory_purge_notice.as_ref().map(|result| {
                    match result {
                        Ok(()) => menu_bar_tray::PurgeStatus::Completed,
                        Err(error) if error.starts_with("Memory purge is cooling down") => {
                            menu_bar_tray::PurgeStatus::CoolingDown
                        }
                        Err(_) => menu_bar_tray::PurgeStatus::Failed,
                    }
                }),
            )
        } else {
            Ok(())
        };
        if let Err(error) = tray_update {
            self.menu_bar_tray_error = Some(error);
        } else if self.menu_bar_tray.is_some() {
            self.menu_bar_tray_error = None;
        }
        let action = self
            .menu_bar_tray
            .as_ref()
            .and_then(menu_bar_tray::MenuBarTray::poll_action);
        match action {
            Some(menu_bar_tray::MenuBarAction::OpenApplication) => {
                self.restore_application_window(context);
            }
            Some(menu_bar_tray::MenuBarAction::QuitApplication) => {
                self.quit_application_window(context);
            }
            Some(menu_bar_tray::MenuBarAction::PurgeMemory) => {
                self.start_memory_purge(memory_automation_ui::PurgeOrigin::Manual);
            }
            None => {}
        }
    }

    #[cfg(target_os = "macos")]
    fn update_main_app_login_item(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending_main_app_login_item else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(status)) => {
                self.main_app_login_item_status = Some(status);
                self.main_app_login_item_error = None;
                self.main_app_login_item_changing = false;
                self.pending_main_app_login_item = None;
            }
            Ok(Err(error)) => {
                self.main_app_login_item_status = None;
                self.main_app_login_item_error = Some(error);
                self.main_app_login_item_changing = false;
                self.pending_main_app_login_item = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.main_app_login_item_status = None;
                self.main_app_login_item_error =
                    Some("Login item status operation stopped unexpectedly.".to_owned());
                self.main_app_login_item_changing = false;
                self.pending_main_app_login_item = None;
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn queue_main_app_login_item_status(&mut self) {
        if self.pending_main_app_login_item.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(service_management::main_app_login_item_status());
        });
        self.main_app_login_item_status = None;
        self.pending_main_app_login_item = Some(receiver);
        self.main_app_login_item_error = None;
        self.main_app_login_item_changing = false;
    }

    #[cfg(target_os = "macos")]
    fn queue_main_app_login_item_change(&mut self, enabled: bool) {
        if self.pending_main_app_login_item.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(service_management::set_main_app_login_item_enabled(enabled));
        });
        self.main_app_login_item_status = None;
        self.pending_main_app_login_item = Some(receiver);
        self.main_app_login_item_error = None;
        self.main_app_login_item_changing = true;
    }

    #[cfg(target_os = "macos")]
    fn queue_menu_bar_agent_change(&mut self, enabled: bool) {
        if self.pending_menu_bar_agent.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(menu_bar_agent::set_enabled(enabled));
        });
        self.pending_menu_bar_agent = Some(receiver);
        self.menu_bar_agent_error = None;
    }

    fn persist_automation(&mut self) {
        match memory_automation::save(&self.automation) {
            Ok(()) => {
                self.automation_notice = None;
                self.automation_last_saved = std::time::Instant::now();
            }
            Err(error) => self.automation_notice = Some(error),
        }
    }

    fn record_automation_action(&mut self, action: &str, target: &str, detail: &str) {
        self.automation
            .record_action(memory_automation::now_millis(), action, target, detail);
        self.persist_automation();
    }

    fn record_cleanup_action(&mut self, result: &Result<String, String>) {
        if let Some((action, target)) = self.pending_cleanup_action_context.take() {
            let detail = result
                .as_ref()
                .map(String::as_str)
                .unwrap_or_else(|error| error.as_str());
            self.record_automation_action(&action, &target, detail);
        }
    }

    fn start_memory_purge(&mut self, origin: memory_automation_ui::PurgeOrigin) {
        if self.pending_memory_purge.is_some() {
            return;
        }
        let now = memory_automation::now_millis();
        if origin == memory_automation_ui::PurgeOrigin::Manual {
            if self.automation.purge_cooling_down(now) {
                self.memory_purge_notice = Some(Err(
                    "Memory purge is cooling down; try again in five minutes.".to_owned(),
                ));
                return;
            }
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(monitoring::purge_memory());
        });
        self.pending_memory_purge = Some((origin, receiver));
        self.memory_purge_notice = None;
    }

    fn start_signature_update(&mut self) {
        if self.windows_software_operations_busy()
            || self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.combined_scan_operations.is_running()
            || self.rootkit_operations.is_running()
            || self.engine_settings_operations.is_busy()
            || self.pending_signature_update.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
            || self.pending_community_signature_update.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(signature_update::update_official());
        });
        self.signature_update = None;
        self.signature_update_error = None;
        self.pending_signature_update = Some(receiver);
    }

    fn start_security_scan(&mut self, target: String, scheduled: bool) -> bool {
        if self.windows_software_operations_busy()
            || self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_security_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
            || platform::clamav_executable().is_none()
        {
            return false;
        }
        let (sender, receiver) = mpsc::channel();
        let scan_target = target.clone();
        std::thread::spawn(move || {
            let _ = sender.send(security::scan_target(&scan_target));
        });
        self.security_scan_target = Some(target);
        self.security_scan_scheduled = scheduled;
        self.scan_report = None;
        self.scan_error = None;
        self.pending_security_scan = Some(receiver);
        true
    }

    fn start_malware_marker_scan(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(malware_markers::scan());
        });
        self.malware_marker_report = None;
        self.malware_marker_error = None;
        self.pending_malware_marker_scan = Some(receiver);
    }

    fn start_process_visibility_scan(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(process_visibility::scan());
        });
        self.process_visibility_report = None;
        self.process_visibility_error = None;
        self.pending_process_visibility_scan = Some(receiver);
    }

    fn start_network_process_scan(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_network_process_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(network_processes::scan());
        });
        self.network_process_report = None;
        self.network_process_error = None;
        self.pending_network_process_scan = Some(receiver);
    }

    fn start_permission_audit(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_permission_audit.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(permission_audit::scan());
        });
        self.permission_audit_report = None;
        self.permission_audit_error = None;
        self.pending_permission_audit = Some(receiver);
    }

    fn start_machunt_audit(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let include_deep_unified_log = self.machunt_deep_log_enabled;
        std::thread::spawn(move || {
            let _ = sender.send(machunt_audit::scan_with_options(include_deep_unified_log));
        });
        self.machunt_audit_report = None;
        self.machunt_audit_error = None;
        self.machunt_export_succeeded = None;
        self.pending_machunt_audit = Some(receiver);
    }

    fn accept_machunt_baseline(&mut self) {
        let Some(snapshot) = self
            .machunt_audit_report
            .as_ref()
            .and_then(|report| report.baseline_snapshot.clone())
        else {
            return;
        };
        let accepted = machunt_audit::accept_baseline(&snapshot).is_ok();
        let message = if accepted {
            "Current persistence and login-item state was saved as the new Machunt baseline."
        } else {
            "The current persistence baseline could not be updated."
        };
        if let Some(report) = self.machunt_audit_report.as_mut() {
            report.notes.retain(|note| {
                !matches!(
                    note.as_str(),
                    "The initial Machunt baseline could not be saved; use the action below to retry."
                        | "The saved Machunt baseline could not be read safely; use the action below to replace it."
                        | "Current persistence and login-item state was saved as the new Machunt baseline."
                        | "The current persistence baseline could not be updated."
                )
            });
            report.notes.push(message.to_owned());
            #[cfg(target_os = "macos")]
            if accepted {
                if let Some(status) = report
                    .check_statuses
                    .iter_mut()
                    .find(|status| status.check == "Saved item comparison")
                {
                    match status.outcome {
                        machunt_audit::CheckOutcome::Finding => {
                            status.summary = "The baseline was updated; previously found additions remain for review.";
                        }
                        machunt_audit::CheckOutcome::Incomplete if report.truncated => {
                            status.summary = "The baseline was updated, but scan results remain incomplete; see scan notes.";
                        }
                        _ => {
                            status.outcome = machunt_audit::CheckOutcome::Clear;
                            status.summary = "The current persistence and login-item state was saved as the new Machunt baseline.";
                        }
                    }
                }
            }
        }
    }

    fn start_launch_item_audit(&mut self) {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(launch_items::scan());
        });
        self.launch_item_report = None;
        self.launch_item_audit_error = None;
        self.pending_launch_item_audit = Some(receiver);
    }

    fn start_composite_security_scan(&mut self, scheduled: bool) -> bool {
        if self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_composite_security_scan.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
        {
            return false;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(composite_audit::scan());
        });
        self.composite_security_report = None;
        self.composite_security_error = None;
        self.composite_security_scheduled = scheduled;
        self.pending_composite_security_scan = Some(receiver);
        true
    }

    fn maybe_start_scheduled_security_scan(&mut self) {
        if self.security_operation_running() {
            return;
        }
        let now = memory_automation::now_millis();
        let Some(interval) = self.automation.security_scan_schedule.interval_millis() else {
            return;
        };
        let due = self
            .automation
            .last_security_scan_at_millis
            .is_none_or(|last| now.saturating_sub(last) >= interval);
        if !due {
            return;
        }
        let target = self.automation.security_scan_target.trim();
        if target.is_empty() || platform::clamav_executable().is_none() {
            return;
        }
        self.start_security_scan(target.to_owned(), true);
    }

    fn maybe_start_scheduled_beaglex_scan(&mut self) {
        if !cfg!(target_os = "macos") {
            return;
        }
        if self.security_operation_running() {
            return;
        }
        let now = memory_automation::now_millis();
        let Some(interval) = self.automation.beaglex_scan_schedule.interval_millis() else {
            return;
        };
        let due = self
            .automation
            .last_beaglex_scan_at_millis
            .is_none_or(|last| now.saturating_sub(last) >= interval);
        if due {
            self.start_composite_security_scan(true);
        }
    }

    fn start_community_signature_update(&mut self) {
        if self.windows_software_operations_busy()
            || self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.pending_signature_update.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_security_scan.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
            || self.pending_community_signature_update.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(community_signatures::update());
        });
        self.community_signature_update = None;
        self.community_signature_update_error = None;
        self.pending_community_signature_update = Some(receiver);
    }

    fn refresh_defender_status(&mut self) {
        if self.pending_defender_status.is_some() {
            return;
        }
        self.defender_loaded = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(defender::collect());
        });
        self.pending_defender_status = Some(receiver);
    }

    fn security_operation_running(&self) -> bool {
        self.security_operation_running_excluding_windows_clear() || {
            #[cfg(windows)]
            {
                self.windows_clear_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    fn security_operation_running_excluding_windows_clear(&self) -> bool {
        #[cfg(windows)]
        let process_management_busy = self.process_management_panel.is_running()
            || (self.page == Page::ProcessManagement
                && self
                    .process_management_panel
                    .has_pending_confirmation());
        #[cfg(not(windows))]
        let process_management_busy = false;
        self.security_operation_running_excluding_process_management() || process_management_busy
    }

    fn security_operation_running_excluding_process_management(&self) -> bool {
        self.security_operation_running_excluding_schedule()
            || self.kudu_schedule_execution_busy()
    }

    fn security_operation_running_excluding_schedule(&self) -> bool {
        #[cfg(windows)]
        let cloud_operation_busy = self.windows_kudu_cloud_panel.is_busy();
        #[cfg(not(windows))]
        let cloud_operation_busy = false;
        #[cfg(windows)]
        let breach_monitor_busy = self.windows_kudu_breach_monitor_panel.is_busy();
        #[cfg(not(windows))]
        let breach_monitor_busy = false;
        #[cfg(windows)]
        let kudu_malware_busy = self
            .kudu_malware_quarantine_panel
            .as_ref()
            .is_some_and(kudu_malware_quarantine_panel::KuduMalwareQuarantinePanel::is_busy);
        #[cfg(not(windows))]
        let kudu_malware_busy = false;
        #[cfg(windows)]
        let game_mode_busy = self.kudu_game_mode_panel.busy();
        #[cfg(not(windows))]
        let game_mode_busy = false;
        #[cfg(windows)]
        let context_menu_busy = self.kudu_context_menu_panel.busy();
        #[cfg(not(windows))]
        let context_menu_busy = false;
        #[cfg(windows)]
        let activation_busy = self.windows_activation_panel.is_busy();
        #[cfg(not(windows))]
        let activation_busy = false;
        #[cfg(windows)]
        let service_manager_busy = self.kudu_service_manager_panel.busy();
        #[cfg(not(windows))]
        let service_manager_busy = false;
        #[cfg(windows)]
        let recovery_busy = self.kudu_recovery_panel.busy();
        #[cfg(not(windows))]
        let recovery_busy = false;
        #[cfg(windows)]
        let driver_manager_busy = self.kudu_driver_manager_panel.busy();
        #[cfg(not(windows))]
        let driver_manager_busy = false;
        #[cfg(windows)]
        let debloater_busy = self.kudu_debloater_panel.busy();
        #[cfg(not(windows))]
        let debloater_busy = false;
        #[cfg(windows)]
        let win11_debloat_busy = self.win11_debloat_panel.busy();
        #[cfg(not(windows))]
        let win11_debloat_busy = false;
        cloud_operation_busy
            || breach_monitor_busy
            || kudu_malware_busy
            || game_mode_busy
            || context_menu_busy
            || activation_busy
            || service_manager_busy
            || recovery_busy
            || driver_manager_busy
            || debloater_busy
            || win11_debloat_busy
            || self
                .windows_firewall_audit_panel
                .as_ref()
                .is_some_and(windows_firewall_audit::KuduFirewallAuditPanel::is_busy)
            || self
                .windows_cve_scanner_panel
                .as_ref()
                .is_some_and(windows_cve_scanner::KuduCveScannerPanel::is_busy)
            || self
                .windows_app_privacy_panel
                .as_ref()
                .is_some_and(windows_app_privacy_panel::WindowsAppPrivacyPanel::is_busy)
            || self
                .windows_privacy_settings_panel
                .as_ref()
                .is_some_and(windows_privacy_settings_panel::WindowsPrivacySettingsPanel::is_busy)
            || self.defender_operations.is_running()
            || self.yara_operations.is_running()
            || self.definition_update_operations.is_running()
            || self.combined_scan_operations.is_running()
            || self.rootkit_operations.is_running()
            || self.engine_settings_operations.is_busy()
            || self.pending_security_scan.is_some()
            || self.pending_malware_marker_scan.is_some()
            || self.pending_process_visibility_scan.is_some()
            || self.pending_network_process_scan.is_some()
            || self.pending_permission_audit.is_some()
            || self.pending_machunt_audit.is_some()
            || self.pending_launch_item_audit.is_some()
            || self.pending_composite_security_scan.is_some()
            || self.pending_signature_update.is_some()
            || self.pending_community_signature_update.is_some()
            || self.pending_quarantine.is_some()
            || self.confirm_quarantine.is_some()
            || (self.page == Page::Monitoring && self.confirm_process_termination.is_some())
            || self.pending_process_termination.is_some()
            || self.windows_software_operations_busy_excluding_schedule()
    }

    fn start_duplicate_scan(&mut self, language: language::Language) {
        if self.cleanup_busy() {
            return;
        }
        let cancellation = archives::CancellationToken::default();
        self.duplicate_activity = Some(self.activity_task_handle.begin_cancellable(
            language::text(language, "cleanup_activity_duplicate_scan_title"),
            language::text(language, "nav_cleanup"),
            cancellation.clone(),
        ));
        let roots = self.duplicate_scan_roots.clone();
        let minimum_mb = self.duplicate_minimum_mb.clone();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = cleanup::scan_duplicates_with_progress(
                &roots,
                &minimum_mb,
                &worker_cancellation,
                &|progress| {
                    let _ = progress_sender.send(progress);
                },
            );
            let _ = sender.send(result);
        });
        self.duplicate_report = None;
        self.duplicate_error = None;
        self.confirm_duplicate_trash = None;
        self.pending_duplicate_scan = Some(receiver);
        self.duplicate_scan_progress = Some(progress_receiver);
        self.duplicate_scan_cancel = Some(cancellation);
    }

    fn start_duplicate_trash(
        &mut self,
        keeper: cleanup::DuplicateFile,
        candidate: cleanup::DuplicateFile,
        hash: [u8; 32],
        language: language::Language,
    ) {
        if self.cleanup_busy() {
            return;
        }
        let Some(roots) = self
            .duplicate_report
            .as_ref()
            .map(|report| report.roots.clone())
        else {
            return;
        };
        self.duplicate_activity = Some(self.activity_task_handle.begin(
            language::text(language, "cleanup_activity_duplicate_trash_title")
                .replace("{trash}", cleanup::trash_name()),
            language::text(language, "nav_cleanup"),
        ));
        self.pending_cleanup_action_context = Some((
            "Move Duplicate to Trash".to_owned(),
            candidate.path.display().to_string(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(cleanup::move_duplicate_to_trash(
                &roots, &keeper, &candidate, hash,
            ));
        });
        self.duplicate_trash_notice = None;
        self.pending_duplicate_trash = Some(receiver);
    }

    fn finish_duplicate_activity(
        &mut self,
        status: app_core::status::OperationStatus,
        summary: String,
    ) {
        if let Some(mut activity) = self.duplicate_activity.take() {
            activity.finish(status, summary);
        }
    }

    fn report_duplicate_scan_progress(&mut self, progress: cleanup::DuplicateScanProgress) {
        let language = self.preferences.language;
        let Some(activity) = self.duplicate_activity.as_mut() else {
            return;
        };
        match progress.phase {
            cleanup::DuplicateScanPhase::DirectoryWalk => activity.progress(
                language::text(language, "cleanup_activity_duplicate_walk_stage"),
                Some(progress.completed),
                None,
                language::text_with_values(
                    language,
                    "cleanup_activity_duplicate_walk_progress",
                    &[("count", progress.completed.to_string())],
                ),
            ),
            cleanup::DuplicateScanPhase::PrefixHashing => activity.progress(
                language::text(language, "cleanup_activity_duplicate_prefix_stage"),
                Some(progress.completed),
                progress.total,
                language::text_with_values(
                    language,
                    "cleanup_activity_duplicate_prefix_progress",
                    &[
                        ("completed", progress.completed.to_string()),
                        ("total", progress.total.unwrap_or_default().to_string()),
                        (
                            "groups",
                            progress.candidate_groups.unwrap_or_default().to_string(),
                        ),
                    ],
                ),
            ),
            cleanup::DuplicateScanPhase::FullHashing => activity.progress(
                language::text(language, "cleanup_activity_duplicate_full_hash_stage"),
                Some(progress.completed),
                progress.total,
                language::text_with_values(
                    language,
                    "cleanup_activity_duplicate_full_hash_progress",
                    &[
                        ("completed", progress.completed.to_string()),
                        ("total", progress.total.unwrap_or_default().to_string()),
                    ],
                ),
            ),
        }
    }

    fn report_empty_folder_scan_progress(&mut self, progress: cleanup::EmptyFolderScanProgress) {
        let language = self.preferences.language;
        let Some(activity) = self.empty_folder_activity.as_mut() else {
            return;
        };
        activity.progress(
            language::text(language, "cleanup_activity_empty_folder_scan_title"),
            Some(progress.completed),
            None,
            language::text_with_values(
                language,
                "cleanup_activity_empty_folder_scan_progress",
                &[("count", progress.completed.to_string())],
            ),
        );
    }

    fn start_empty_folder_scan(&mut self) {
        if self.cleanup_busy() {
            return;
        }
        let cancellation = archives::CancellationToken::default();
        self.empty_folder_activity = Some(self.activity_task_handle.begin_cancellable(
            language::text(
                self.preferences.language,
                "cleanup_activity_empty_folder_scan_title",
            ),
            language::text(self.preferences.language, "nav_cleanup"),
            cancellation.clone(),
        ));
        let path = self.cleanup_path.clone();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = cleanup::scan_empty_folders_with_progress(
                &path,
                &worker_cancellation,
                &|progress| {
                    let _ = progress_sender.send(progress);
                },
            );
            let _ = sender.send(result);
        });
        self.empty_folder_report = None;
        self.empty_folder_error = None;
        self.confirm_empty_folder_trash = None;
        self.pending_empty_folder_scan = Some(receiver);
        self.empty_folder_scan_progress = Some(progress_receiver);
        self.empty_folder_scan_cancel = Some(cancellation);
    }

    fn start_empty_folder_trash(&mut self, folder: std::path::PathBuf) {
        if self.cleanup_busy() {
            return;
        }
        let Some(root) = self
            .empty_folder_report
            .as_ref()
            .map(|report| report.root.clone())
        else {
            return;
        };
        self.empty_folder_activity = Some(
            self.activity_task_handle.begin(
                language::text(
                    self.preferences.language,
                    "cleanup_activity_empty_folder_trash_title",
                )
                .replace("{trash}", cleanup::trash_name()),
                language::text(self.preferences.language, "nav_cleanup"),
            ),
        );
        self.pending_cleanup_action_context = Some((
            "Move Empty Folder to Trash".to_owned(),
            folder.display().to_string(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(cleanup::move_empty_folder_to_trash(&root, &folder));
        });
        self.empty_folder_trash_notice = None;
        self.pending_empty_folder_trash = Some(receiver);
    }

    fn finish_empty_folder_activity(
        &mut self,
        status: app_core::status::OperationStatus,
        summary: String,
    ) {
        if let Some(mut activity) = self.empty_folder_activity.take() {
            activity.finish(status, summary);
        }
    }

    fn start_orphan_scan(&mut self) {
        if self.cleanup_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macos_orphans::scan());
        });
        self.orphan_report = None;
        self.orphan_error = None;
        self.confirm_orphan_trash = None;
        self.pending_orphan_scan = Some(receiver);
    }

    fn start_orphan_trash(&mut self, candidate: macos_orphans::OrphanCandidate) {
        if self.cleanup_busy() {
            return;
        }
        self.pending_cleanup_action_context = Some((
            "Move macOS Leftover to Trash".to_owned(),
            candidate.path.display().to_string(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macos_orphans::move_to_trash(&candidate));
        });
        self.orphan_trash_notice = None;
        self.pending_orphan_trash = Some(receiver);
    }

    fn cleanup_busy(&self) -> bool {
        self.cleanup_busy_excluding_schedule() || self.kudu_schedule_execution_busy()
    }

    fn cleanup_busy_excluding_schedule(&self) -> bool {
        self.cleanup_busy_excluding_full_disk_panel()
            || {
                #[cfg(windows)]
                {
                    self.full_disk_large_files_panel.is_busy()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
    }

    fn cleanup_busy_excluding_full_disk_panel(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels() || {
            #[cfg(windows)]
            {
                self.ccleaner_rule_estimate_panel.is_busy()
                    || self.ccleaner_rule_execution_panel.is_busy()
                    || self.ccleaner_rule_store_panel.is_busy()
                    || self.ccleaner_space_usage_panel.is_busy()
                    || self.ccleaner_download_organizer_panel.is_busy()
                    || self.ccleaner_softlink_panel.is_busy()
                    || self.ccleaner_cache_migration_panel.is_busy()
                    || self.just_clean_c_drive_panel.is_busy()
                    || self.kudu_leftovers_panel.is_busy()
                    || self.kudu_invalid_shortcuts_panel.is_busy()
                    || self.kudu_network_cleanup_panel.is_busy()
                    || self.kudu_registry_cleaner_panel.is_busy()
                    || self.kudu_disk_analyzer_panel.is_busy()
                    || self.kudu_disk_maintenance_panel.is_busy()
                    || self.kudu_disk_repair_panel.is_busy()
                    || self.kudu_storage_history_panel.is_busy()
                    || self.kudu_file_shredder_panel.is_busy()
                    || self.kudu_downloads_review_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    #[cfg(windows)]
    fn schedule_host_busy(&self) -> bool {
        self.cleanup_busy_excluding_schedule()
            || self.security_operation_running_excluding_schedule()
            || self.process_management_panel.is_running()
            || (self.page == Page::ProcessManagement
                && self.process_management_panel.has_pending_confirmation())
            || self.windows_software_operations_busy_excluding_schedule()
            || self.win11_debloat_panel.busy()
    }

    #[cfg(unix)]
    fn schedule_host_busy(&self) -> bool {
        self.cleanup_busy_excluding_schedule()
            || self.security_operation_running_excluding_schedule()
            || self.posix_kudu_malware_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_invalid_shortcuts(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels() || {
            #[cfg(windows)]
            {
                self.kudu_network_cleanup_panel.is_busy()
                    || self.kudu_registry_cleaner_panel.is_busy()
                    || self.kudu_disk_analyzer_panel.is_busy()
                    || self.kudu_disk_maintenance_panel.is_busy()
                    || self.kudu_disk_repair_panel.is_busy()
                    || self.kudu_storage_history_panel.is_busy()
                    || self.kudu_file_shredder_panel.is_busy()
                    || self.kudu_downloads_review_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_network_cleanup(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels() || {
            #[cfg(windows)]
            {
                self.kudu_invalid_shortcuts_panel.is_busy()
                    || self.kudu_registry_cleaner_panel.is_busy()
                    || self.kudu_disk_analyzer_panel.is_busy()
                    || self.kudu_disk_maintenance_panel.is_busy()
                    || self.kudu_disk_repair_panel.is_busy()
                    || self.kudu_storage_history_panel.is_busy()
                    || self.kudu_file_shredder_panel.is_busy()
                    || self.kudu_downloads_review_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_registry_cleaner(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_disk_analyzer(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_disk_maintenance(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_disk_repair(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_downloads_review(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_storage_history(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    #[cfg(unix)]
    fn cleanup_busy_excluding_storage_history(&self) -> bool {
        self.cleanup_busy()
            || self.kudu_privacy_traces_panel.is_busy()
            || self.posix_kudu_malware_panel.is_busy()
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_file_shredder(&self) -> bool {
        self.cleanup_busy_excluding_specialized_panels()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    fn cleanup_busy_excluding_specialized_panels(&self) -> bool {
        self.cleanup_busy_excluding_windows_clear_base() || {
            #[cfg(windows)]
            {
                self.windows_clear_panel.is_busy()
                    || self.ccleaner_rule_execution_panel.is_busy()
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    fn cleanup_busy_excluding_windows_clear_base(&self) -> bool {
        self.pending_cleanup_scan.is_some()
            || self.pending_large_file_profile_refresh.is_some()
            || self.pending_duplicate_scan.is_some()
            || self.pending_empty_folder_scan.is_some()
            || self.pending_empty_folder_trash.is_some()
            || self.pending_large_file_trash.is_some()
            || self.pending_duplicate_trash.is_some()
            || self.pending_orphan_scan.is_some()
            || self.pending_orphan_trash.is_some()
            || {
                let mut busy = false;
                #[cfg(windows)]
                {
                    busy |= self.app_space.busy()
                        || self.kudu_cleanup_receipts.busy()
                        || self.scheduled_cleanup_panel.busy()
                        || self.kudu_context_menu_panel.busy()
                        || self.windows_association_restore_panel.is_busy()
                        || self.windows_activation_panel.is_busy()
                        || self.kudu_service_manager_panel.busy()
                        || self.kudu_recovery_panel.busy()
                        || self.kudu_driver_manager_panel.busy()
                        || self.kudu_game_mode_panel.busy()
                        || self.compute_sharing_panel.is_busy()
                        || self.user_data_migration_panel.is_busy()
                        || self.software_move_panel.is_busy();
                    busy |= self.stale_uninstall_panel.is_busy();
                }
                #[cfg(target_os = "macos")]
                {
                    busy |= self.macos_cache_panel.busy()
                        || self.uninstall_history_panel.busy()
                        || self.mac_app_uninstall_panel.busy();
                }
                #[cfg(any(unix, windows))]
                {
                    busy |= self.kudu_privacy_traces_panel.is_busy();
                }
                #[cfg(unix)]
                {
                    busy |= self.posix_system_cleanup_panel.busy()
                        || self.kudu_cleanup_receipts.busy();
                }
                busy
            }
    }

    #[cfg(windows)]
    fn cleanup_busy_excluding_windows_clear(&self) -> bool {
        self.cleanup_busy_excluding_windows_clear_base()
            || self.kudu_schedule_execution_busy()
            || self.ccleaner_rule_estimate_panel.is_busy()
            || self.ccleaner_rule_execution_panel.is_busy()
            || self.ccleaner_rule_store_panel.is_busy()
            || self.ccleaner_space_usage_panel.is_busy()
            || self.ccleaner_download_organizer_panel.is_busy()
            || self.ccleaner_softlink_panel.is_busy()
            || self.ccleaner_cache_migration_panel.is_busy()
            || self.just_clean_c_drive_panel.is_busy()
            || self.kudu_leftovers_panel.is_busy()
            || self.kudu_invalid_shortcuts_panel.is_busy()
            || self.kudu_network_cleanup_panel.is_busy()
            || self.kudu_registry_cleaner_panel.is_busy()
            || self.kudu_disk_analyzer_panel.is_busy()
            || self.kudu_disk_maintenance_panel.is_busy()
            || self.kudu_disk_repair_panel.is_busy()
            || self.kudu_storage_history_panel.is_busy()
            || self.kudu_file_shredder_panel.is_busy()
            || self.kudu_downloads_review_panel.is_busy()
    }

    fn refresh_ports(&mut self) {
        if self.pending_ports.is_some()
            || self.pending_operation.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
        {
            return;
        }
        self.ports_loaded = true;
        self.ports_error = None;
        self.update_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::scan());
        });
        self.pending_ports = Some(receiver);
    }

    fn refresh_brew(&mut self) {
        if self.pending_brew.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
            || self.pending_brew_prepare.is_some()
        {
            return;
        }
        self.brew_loaded = true;
        self.brew_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(homebrew::scan());
        });
        self.pending_brew = Some(receiver);
    }

    fn prepare_brew(&mut self) {
        if self.pending_brew_prepare.is_some()
            || self.pending_brew.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        self.brew_notice = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(homebrew::ensure_available());
        });
        self.pending_brew_prepare = Some(receiver);
    }

    fn refresh_linux_packages(&mut self) {
        if self.pending_linux_packages.is_some() {
            return;
        }
        self.linux_loaded = true;
        self.linux_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(linux_packages::scan());
        });
        self.pending_linux_packages = Some(receiver);
    }

    fn search_linux_catalog(&mut self) {
        if self.pending_linux_search.is_some() {
            return;
        }
        let query = self.linux_query.clone();
        self.linux_results.clear();
        self.linux_search_error = None;
        self.linux_searched = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(linux_search::search(&query));
        });
        self.pending_linux_search = Some(receiver);
    }

    fn refresh_windows_updates(&mut self) {
        if self.security_operation_running() {
            return;
        }
        self.windows_updates_loaded = true;
        self.windows_updates_error = None;
        let managers = self.engine_settings_operations.software_order();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(windows_updates::scan(&managers));
        });
        self.pending_windows_updates = Some(receiver);
    }

    fn start_windows_update(
        &mut self,
        item: app_core::kudu_software_updater::SoftwareUpdateRequestItem,
    ) {
        if self.security_operation_running() {
            return;
        }
        if !self.windows_updates.as_ref().is_some_and(|report| {
            report
                .apps
                .iter()
                .any(|package| package.id == item.id && package.source == item.source)
        }) {
            self.windows_update_notice = Some(Err(
                "Rescan the selected Windows package managers before updating this package."
                    .to_owned(),
            ));
            return;
        }
        let task = item.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(windows_updates::update(&task));
        });
        self.running_windows_update = Some(item);
        self.pending_windows_update = Some(receiver);
        self.windows_update_notice = None;
    }

    fn start_windows_package_action(
        &mut self,
        action: windows_updates::PackageAction,
        item: app_core::kudu_software_updater::SoftwareUpdateRequestItem,
    ) {
        if self.security_operation_running() {
            return;
        }
        use app_core::kudu_software_updater::{
            package_manager_for_source, validate_software_update_id,
        };
        if !validate_software_update_id(&item.id, &item.source)
            || !matches!(
                item.source.as_str(),
                "winget" | "msstore" | "choco" | "scoop" | "npm"
            )
        {
            self.windows_update_notice = Some(Err("Invalid Windows package ID or source.".into()));
            return;
        }
        let manager = package_manager_for_source(&item.source);
        let Some(report) = self.windows_updates.as_ref() else {
            self.windows_update_notice = Some(Err(
                "Scan the Windows package managers before installing or uninstalling software."
                    .into(),
            ));
            return;
        };
        match action {
            windows_updates::PackageAction::Install => {
                let already_installed = report.apps.iter().any(|package| {
                    package.id.eq_ignore_ascii_case(&item.id) && package.source == item.source
                }) || report.up_to_date.iter().any(|package| {
                    package.id.eq_ignore_ascii_case(&item.id) && package.source == item.source
                });
                if already_installed {
                    self.windows_update_notice = Some(Err(
                        "This package is already installed from the selected source; use Update or uninstall it first."
                            .into(),
                    ));
                    return;
                }
                if !report
                    .managers
                    .iter()
                    .any(|status| status.name == manager && status.available)
                {
                    self.windows_update_notice = Some(Err(format!(
                        "{} must be available in the latest scan before installing packages.",
                        manager.label()
                    )));
                    return;
                }
            }
            windows_updates::PackageAction::Uninstall => {
                let installed = report
                    .apps
                    .iter()
                    .any(|package| package.id == item.id && package.source == item.source)
                    || report
                        .up_to_date
                        .iter()
                        .any(|package| package.id == item.id && package.source == item.source);
                if !installed {
                    self.windows_update_notice = Some(Err(
                        "The selected package is not in the latest installed inventory; rescan before uninstalling."
                            .into(),
                    ));
                    return;
                }
            }
        }
        let task = item.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(windows_updates::package_action(action, &task));
        });
        self.running_windows_package_action = Some((action, item));
        self.pending_windows_package_action = Some(receiver);
        self.windows_update_notice = None;
    }

    fn search_brew(&mut self) {
        if self.pending_brew_search.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        let query = self.brew_query.clone();
        self.brew_searched = true;
        self.brew_results.clear();
        self.brew_search_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(homebrew::search(&query));
        });
        self.pending_brew_search = Some(receiver);
    }

    fn start_brew_operation(&mut self, operation: BrewOperation) {
        if self.pending_brew.is_some()
            || self.pending_repo_store_install.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_search.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.pending_brew_output.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        let title_key = match operation.action {
            homebrew::BrewAction::Install => "activity_task_homebrew_install_package",
            homebrew::BrewAction::Upgrade => "activity_task_homebrew_upgrade_package",
            homebrew::BrewAction::Uninstall => "activity_task_homebrew_uninstall_package",
        };
        self.begin_brew_operation_activity(title_key);
        let (sender, receiver) = mpsc::channel();
        let (output_sender, output_receiver) = mpsc::sync_channel(128);
        let task = operation.clone();
        std::thread::spawn(move || {
            let result = homebrew::run_operation_with_output(&task, |line| {
                let _ = output_sender.send(line);
            });
            drop(output_sender);
            let _ = sender.send(result);
        });
        self.running_brew_operation = Some(operation);
        self.pending_brew_operation = Some(receiver);
        self.pending_brew_output = Some(output_receiver);
        self.brew_notice = None;
    }

    fn start_brew_batch(&mut self, plan: BatchUpgrade) {
        if self.pending_brew.is_some()
            || self.pending_repo_store_install.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_search.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.pending_brew_output.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        self.begin_brew_operation_activity("activity_task_homebrew_batch_upgrade");
        let (sender, receiver) = mpsc::channel();
        let (output_sender, output_receiver) = mpsc::sync_channel(128);
        let task = plan.clone();
        std::thread::spawn(move || {
            let result = homebrew::run_batch_upgrade_with_output(&task, |line| {
                let _ = output_sender.send(line);
            });
            drop(output_sender);
            let _ = sender.send(result);
        });
        self.running_brew_batch = Some(plan);
        self.pending_brew_batch = Some(receiver);
        self.pending_brew_output = Some(output_receiver);
        self.brew_notice = None;
    }

    fn start_brew_uninstall(&mut self, plan: BatchUninstall) {
        if self.pending_brew.is_some()
            || self.pending_repo_store_install.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_search.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.pending_brew_output.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        self.begin_brew_operation_activity("activity_task_homebrew_batch_uninstall");
        let (sender, receiver) = mpsc::channel();
        let (output_sender, output_receiver) = mpsc::sync_channel(128);
        let task = plan.clone();
        std::thread::spawn(move || {
            let result = homebrew::run_batch_uninstall_with_output(&task, |line| {
                let _ = output_sender.send(line);
            });
            drop(output_sender);
            let _ = sender.send(result);
        });
        self.running_brew_uninstall = Some(plan);
        self.pending_brew_uninstall = Some(receiver);
        self.pending_brew_output = Some(output_receiver);
        self.brew_notice = None;
    }

    fn begin_brew_operation_activity(&mut self, title_key: &str) {
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, title_key),
            language::text(language_id, "nav_packages"),
        );
        activity.progress(
            language::text(language_id, "activity_task_homebrew_operation_stage"),
            None,
            None,
            "",
        );
        self.brew_operation_activity_task = Some(activity);
        self.brew_operation_activity_language = Some(language_id);
    }

    fn finish_brew_operation_activity(&mut self, succeeded: bool) {
        let language_id = self
            .brew_operation_activity_language
            .unwrap_or(self.preferences.language);
        let (status, summary_key) = if succeeded {
            (
                app_core::status::OperationStatus::Success,
                "activity_task_homebrew_operation_success",
            )
        } else {
            (
                app_core::status::OperationStatus::Failure,
                "activity_task_homebrew_operation_failure",
            )
        };
        if let Some(task) = &mut self.brew_operation_activity_task {
            task.finish(status, language::text(language_id, summary_key));
        }
        self.brew_operation_activity_task = None;
        self.brew_operation_activity_language = None;
    }

    fn start_brew_update(&mut self) {
        if self.pending_brew.is_some()
            || self.pending_repo_store_install.is_some()
            || self.pending_brew_operation.is_some()
            || self.pending_brew_search.is_some()
            || self.pending_brew_batch.is_some()
            || self.pending_brew_uninstall.is_some()
            || self.pending_brew_output.is_some()
            || self.homebrew_cask_update_busy()
            || self.pending_brew_update.is_some()
        {
            return;
        }
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_homebrew_metadata_update"),
            language::text(language_id, "nav_packages"),
        );
        activity.progress(
            language::text(language_id, "activity_task_homebrew_metadata_update_stage"),
            None,
            None,
            "",
        );
        let (sender, receiver) = mpsc::channel();
        let (output_sender, output_receiver) = mpsc::sync_channel(128);
        std::thread::spawn(move || {
            let result = homebrew::update_catalog_with_output(|line| {
                let _ = output_sender.send(line);
            });
            drop(output_sender);
            let _ = sender.send(result);
        });
        self.brew_update_activity_task = Some(activity);
        self.brew_update_activity_language = Some(language_id);
        self.pending_brew_update = Some(receiver);
        self.pending_brew_output = Some(output_receiver);
        self.brew_notice = None;
    }

    fn finish_brew_update_activity(&mut self, succeeded: bool) {
        let language_id = self
            .brew_update_activity_language
            .unwrap_or(self.preferences.language);
        let (status, summary_key) = if succeeded {
            (
                app_core::status::OperationStatus::Success,
                "activity_task_homebrew_metadata_update_success",
            )
        } else {
            (
                app_core::status::OperationStatus::Failure,
                "activity_task_homebrew_metadata_update_failure",
            )
        };
        if let Some(task) = &mut self.brew_update_activity_task {
            task.finish(status, language::text(language_id, summary_key));
        }
        self.brew_update_activity_task = None;
        self.brew_update_activity_language = None;
    }

    fn search_catalog(&mut self) {
        if self.pending_catalog.is_some() {
            return;
        }
        let query = self.catalog_query.clone();
        self.catalog_error = None;
        self.catalog_results.clear();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::search(&query));
        });
        self.pending_catalog = Some(receiver);
    }

    fn refresh_mas(&mut self) {
        if self.pending_mas.is_some() || self.pending_mas_operation.is_some() {
            return;
        }
        self.mas_loaded = true;
        self.mas_error = None;
        self.mas_inventory = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(app_store::scan_installed());
        });
        self.pending_mas = Some(receiver);
    }

    fn start_mas_operation(&mut self, operation: app_store::MasOperation) {
        if self.pending_repo_store_install.is_some()
            || self.pending_mas.is_some()
            || self.pending_mas_operation.is_some()
        {
            return;
        }
        let task = operation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(app_store::perform(&task));
        });
        self.running_mas_operation = Some(operation);
        self.pending_mas_operation = Some(receiver);
        self.mas_notice = None;
    }

    fn search_app_store(&mut self) {
        if self.pending_app_store.is_some() {
            return;
        }
        let query = self.app_store_query.clone();
        let region = self.preferences.app_store_region;
        self.app_store_error = None;
        self.app_store_results.clear();
        self.app_store_searched = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(app_store::search(&query, region));
        });
        self.pending_app_store = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn search_repo_store(&mut self) {
        if self.pending_repo_store_search.is_some()
            || self.pending_repo_store_prepare.is_some()
            || self.pending_repo_store_install.is_some()
        {
            return;
        }
        let query = self.repo_store_query.trim().to_owned();
        self.repo_store_results.clear();
        self.repo_store_error = None;
        self.repo_store_notice = None;
        self.repo_store_searched = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(repo_store::search(&query));
        });
        self.pending_repo_store_search = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn prepare_repo_store_install(&mut self, repository: String) {
        if self.pending_repo_store_prepare.is_some() || self.pending_repo_store_install.is_some() {
            return;
        }
        self.repo_store_candidate = None;
        self.repo_store_error = None;
        self.repo_store_notice = None;
        self.repo_store_install_logs.clear();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(repo_store::prepare_install(&repository));
        });
        self.pending_repo_store_prepare = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn start_repo_store_install(&mut self) {
        if self.pending_repo_store_install.is_some() {
            return;
        }
        if self.sparkle_update_busy() {
            self.repo_store_error = Some(
                language::text(self.preferences.language, "packages_repo_store_busy").to_owned(),
            );
            return;
        }
        let Some(plan) = self.repo_store_candidate.clone() else {
            return;
        };
        self.repo_store_error = None;
        let cancel = archives::CancellationToken::default();
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_repo_store_install"),
            language::text(language_id, "nav_packages"),
        );
        task.progress(
            language::text(language_id, "activity_task_repo_store_download"),
            Some(0),
            Some(plan.size),
            plan.asset_name.clone(),
        );
        let worker_cancel = cancel.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || repo_store::install(&plan, worker_cancel, sender));
        self.repo_store_notice = None;
        self.repo_store_install_progress = None;
        self.repo_store_install_cancel = Some(cancel);
        self.repo_store_install_task = Some(task);
        self.pending_repo_store_install = Some(receiver);
    }

    #[cfg(target_os = "macos")]
    fn poll_repo_store_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_repo_store_search {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.repo_store_results = results;
                    self.pending_repo_store_search = None;
                }
                Ok(Err(error)) => {
                    self.repo_store_error = Some(error);
                    self.pending_repo_store_search = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.repo_store_error = Some(
                        "Repo Store search stopped unexpectedly.".to_owned(),
                    );
                    self.pending_repo_store_search = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_repo_store_prepare {
            match receiver.try_recv() {
                Ok(Ok(plan)) => {
                    self.repo_store_candidate = Some(plan);
                    self.repo_store_review_open = true;
                    self.pending_repo_store_prepare = None;
                }
                Ok(Err(error)) => {
                    self.repo_store_error = Some(error);
                    self.pending_repo_store_prepare = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.repo_store_error = Some(
                        "GitHub release lookup stopped unexpectedly.".to_owned(),
                    );
                    self.pending_repo_store_prepare = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let mut events = Vec::new();
        let mut install_worker_disconnected = false;
        if let Some(receiver) = &self.pending_repo_store_install {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        install_worker_disconnected = true;
                        break;
                    }
                }
            }
        }
        let has_terminal_event = events
            .iter()
            .any(|event| matches!(event, repo_store::InstallEvent::Finished(_)));
        for event in events {
            match event {
                repo_store::InstallEvent::Progress {
                    stage,
                    completed,
                    total,
                    message,
                } => {
                    self.repo_store_install_progress =
                        Some((stage.clone(), completed, total, message.clone()));
                    if let Some(task) = &mut self.repo_store_install_task {
                        let stage_label = match stage.as_str() {
                            "Downloading release package" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_downloading",
                            ),
                            "Download complete" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_download_complete",
                            ),
                            "Mounting release disk image" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_mounting",
                            ),
                            "Extracting release archive" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_extracting",
                            ),
                            "Waiting for administrator authorization" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_authorization",
                            ),
                            "Complete" => language::text(
                                self.preferences.language,
                                "packages_repo_store_stage_complete",
                            ),
                            _ => &stage,
                        };
                        task.progress(stage_label, completed, total, message);
                    }
                }
                repo_store::InstallEvent::Log(message) => {
                    if self.repo_store_install_logs.len() == 100 {
                        self.repo_store_install_logs.remove(0);
                    }
                    self.repo_store_install_logs.push(message);
                }
                repo_store::InstallEvent::Finished(result) => {
                    let cancelled = self
                        .repo_store_install_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    if let Some(task) = &mut self.repo_store_install_task {
                        let status = match &result {
                            Ok(_) => app_core::status::OperationStatus::Success,
                            Err(_) if cancelled => app_core::status::OperationStatus::Cancelled,
                            Err(_) => app_core::status::OperationStatus::Failure,
                        };
                        task.finish(status, result.clone().unwrap_or_else(|error| error));
                    }
                    let succeeded = result.is_ok();
                    self.repo_store_notice = Some(result);
                    self.pending_repo_store_install = None;
                    self.repo_store_install_cancel = None;
                    self.repo_store_install_task = None;
                    self.repo_store_candidate = None;
                    if succeeded {
                        self.refresh_applications();
                    }
                }
            }
        }
        if install_worker_disconnected && !has_terminal_event {
            if let Some(task) = &mut self.repo_store_install_task {
                task.finish(
                    app_core::status::OperationStatus::Unknown,
                    "Repo Store installation stopped without a final result.",
                );
            }
            self.repo_store_notice = Some(Err(
                "Repo Store installation stopped unexpectedly; verify the application before retrying."
                    .to_owned(),
            ));
            self.pending_repo_store_install = None;
            self.repo_store_install_cancel = None;
            self.repo_store_install_task = None;
            self.repo_store_candidate = None;
        }
        if self.pending_repo_store_install.is_some() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn start_port_operation(&mut self, operation: PortOperation) {
        if self.pending_repo_store_install.is_some()
            || self.pending_operation.is_some()
            || self.pending_ports.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let task = operation.clone();
        std::thread::spawn(move || {
            let _ = sender.send(macports::perform(&task));
        });
        self.running_operation = Some(operation);
        self.pending_operation = Some(receiver);
        self.operation_notice = None;
    }

    fn start_port_install_queue(&mut self) {
        if self.install_queue.is_empty()
            || self.pending_repo_store_install.is_some()
            || self.pending_operation.is_some()
            || self.pending_ports.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
        {
            return;
        }
        let names = self.install_queue.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::perform_install_queue(&names));
        });
        self.pending_operation = Some(receiver);
        self.running_install_queue = true;
        self.operation_notice = None;
    }

    fn start_port_batch(&mut self, plan: PortBatchUpgrade) {
        if self.pending_repo_store_install.is_some()
            || self.pending_operation.is_some()
            || self.pending_ports.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let task = plan.clone();
        std::thread::spawn(move || {
            let _ = sender.send(macports::perform_batch_upgrade(&task));
        });
        self.running_port_batch = Some(plan);
        self.pending_port_batch = Some(receiver);
        self.operation_notice = None;
    }

    fn start_port_selfupdate(&mut self) {
        if self.pending_repo_store_install.is_some()
            || self.pending_ports.is_some()
            || self.pending_operation.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
            || self.pending_port_source_apply.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::perform_selfupdate());
        });
        self.pending_port_selfupdate = Some(receiver);
        self.operation_notice = None;
    }

    fn load_port_source(&mut self) {
        if self.pending_port_source.is_some() || self.pending_port_source_apply.is_some() {
            return;
        }
        self.port_source_loaded = true;
        self.port_source_error = None;
        self.port_source = None;
        self.port_source_preview = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports_source::load());
        });
        self.pending_port_source = Some(receiver);
    }

    fn preview_port_source(&mut self) {
        let Some(source) = &self.port_source else {
            return;
        };
        match macports_source::preview_change(source, &self.port_source_input) {
            Ok(preview) => {
                self.port_source_preview = Some(preview);
                self.port_source_error = None;
            }
            Err(error) => {
                self.port_source_preview = None;
                self.port_source_error = Some(error);
            }
        }
    }

    fn apply_port_source(&mut self) {
        let Some(preview) = self.port_source_preview.clone() else {
            return;
        };
        if self.pending_port_source.is_some()
            || self.pending_repo_store_install.is_some()
            || self.pending_port_source_apply.is_some()
            || self.pending_ports.is_some()
            || self.pending_operation.is_some()
            || self.pending_port_batch.is_some()
            || self.pending_port_selfupdate.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports_source::apply(&preview));
        });
        self.pending_port_source_apply = Some(receiver);
        self.port_source_notice = None;
    }

    fn fetch_hosts_preview(&mut self) {
        if self.pending_hosts_preview.is_some() || self.pending_hosts_apply.is_some() {
            return;
        }
        self.hosts_preview = None;
        self.hosts_notice = None;
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_hosts_preview"),
            language::text(language_id, "nav_hosts"),
        );
        task.progress(
            language::text(language_id, "activity_task_hosts_preview_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hosts::preview());
        });
        self.hosts_preview_task = Some(task);
        self.pending_hosts_preview = Some(receiver);
    }

    fn apply_hosts_preview(&mut self) {
        let Some(preview) = self.hosts_preview.clone() else {
            return;
        };
        if self.pending_hosts_apply.is_some()
            || self.pending_hosts_preview.is_some()
            || self.pending_hosts_integrity.is_some()
        {
            return;
        }
        self.hosts_notice = None;
        self.hosts_integrity_report = None;
        self.hosts_integrity_error = None;
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_hosts_apply"),
            language::text(language_id, "nav_hosts"),
        );
        task.progress(
            language::text(language_id, "activity_task_hosts_apply_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hosts::apply(&preview));
        });
        self.hosts_apply_task = Some(task);
        self.pending_hosts_apply = Some(receiver);
    }

    fn start_hosts_integrity_check(&mut self) {
        if self.pending_hosts_integrity.is_some() || self.pending_hosts_apply.is_some() {
            return;
        }
        self.hosts_integrity_report = None;
        self.hosts_integrity_error = None;
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_hosts_integrity"),
            language::text(language_id, "nav_hosts"),
        );
        task.progress(
            language::text(language_id, "activity_task_hosts_integrity_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hosts::inspect_integrity());
        });
        self.hosts_integrity_task = Some(task);
        self.pending_hosts_integrity = Some(receiver);
    }

    fn inspect_archive(&mut self) {
        if self.pending_archive_preview.is_some() || self.pending_archive_extract.is_some() {
            return;
        }
        let path = self.archive_path.clone();
        let password = self.archive_password.clone();
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_archive_preview"),
            language::text(language_id, "nav_archives"),
        );
        task.progress(
            language::text(language_id, "activity_task_archive_preview_stage"),
            None,
            None,
            path.clone(),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(archives::preview_with_password(&path, &password));
        });
        self.archive_preview = None;
        self.archive_notice = None;
        self.archive_preview_task = Some(task);
        self.pending_archive_preview = Some(receiver);
    }

    fn extract_archive(&mut self) {
        #[cfg(target_os = "macos")]
        if self.archive_default_handler.is_some() {
            return;
        }
        let Some(preview) = self.archive_preview.clone() else {
            return;
        };
        if preview.requires_password && self.archive_password.is_empty() {
            return;
        }
        if self.pending_archive_preview.is_some() || self.pending_archive_extract.is_some() {
            return;
        }
        let cancel = archives::CancellationToken::default();
        let password = self.archive_password.clone();
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin_cancellable(
            language::text(language_id, "activity_task_archive_extract"),
            language::text(language_id, "nav_archives"),
            cancel.clone(),
        );
        task.progress(
            language::text(language_id, "activity_task_archive_extract_stage"),
            Some(0),
            Some(100),
            String::new(),
        );
        let progress =
            std::sync::Arc::new(std::sync::Mutex::new(archives::TaskProgress::default()));
        let worker_cancel = cancel.clone();
        let worker_progress = std::sync::Arc::clone(&progress);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(archives::extract_with_password_progress(
                &preview,
                worker_cancel,
                worker_progress,
                &password,
            ));
        });
        self.archive_notice = None;
        self.archive_extract_task = Some(task);
        self.archive_extract_progress = Some(progress);
        self.archive_extract_cancel = Some(cancel);
        self.pending_archive_extract = Some(receiver);
    }

    fn clear_archive_password(&mut self) {
        self.archive_password.zeroize();
    }

    fn inspect_compression_input(&mut self) {
        if self.pending_compression_preview.is_some() || self.pending_compression.is_some() {
            return;
        }
        let paths = if self.compression_inputs.is_empty() {
            vec![std::path::PathBuf::from(self.compression_path.trim())]
        } else {
            self.compression_inputs.clone()
        };
        let format = self.compression_format;
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_compression_preview"),
            language::text(language_id, "nav_archives"),
        );
        task.progress(
            language::text(language_id, "activity_task_compression_preview_stage"),
            None,
            None,
            language::text_with_values(
                language_id,
                "activity_task_compression_preview_inputs",
                &[("count", paths.len().to_string())],
            ),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(archives::preview_compression_inputs(&paths, format));
        });
        self.compression_preview = None;
        self.compression_notice = None;
        self.compression_preview_task = Some(task);
        self.pending_compression_preview = Some(receiver);
    }

    fn compress_input(&mut self) {
        #[cfg(target_os = "macos")]
        if self.archive_default_handler.is_some() {
            return;
        }
        let Some(preview) = self.compression_preview.clone() else {
            return;
        };
        if self.pending_compression_preview.is_some() || self.pending_compression.is_some() {
            return;
        }
        let cancel = archives::CancellationToken::default();
        let language_id = self.preferences.language;
        let mut task = self.activity_task_handle.begin_cancellable(
            language::text(language_id, "activity_task_compress"),
            language::text(language_id, "nav_archives"),
            cancel.clone(),
        );
        task.progress(
            language::text(language_id, "activity_task_compress_stage"),
            Some(0),
            Some(100),
            String::new(),
        );
        let progress =
            std::sync::Arc::new(std::sync::Mutex::new(archives::TaskProgress::default()));
        let worker_cancel = cancel.clone();
        let worker_progress = std::sync::Arc::clone(&progress);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(archives::compress_with_progress(
                &preview,
                worker_cancel,
                worker_progress,
            ));
        });
        self.compression_notice = None;
        self.compression_task = Some(task);
        self.compression_progress = Some(progress);
        self.compression_cancel = Some(cancel);
        self.pending_compression = Some(receiver);
    }

    fn poll_brew_output(&mut self) {
        let mut lines = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.pending_brew_output {
            for _ in 0..256 {
                match receiver.try_recv() {
                    Ok(line) => lines.push(line),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.pending_brew_output = None;
        }
        if let Some(task) = &self.brew_operation_activity_task {
            for line in &lines {
                task.log(line.clone());
            }
        }
        if let Some(task) = &self.brew_update_activity_task {
            for line in lines {
                task.log(line);
            }
        }
    }

    fn poll_tasks(&mut self, context: &egui::Context) {
        self.poll_brew_output();
        self.activity_task_center.poll(context);
        #[cfg(target_os = "macos")]
        self.poll_repo_store_tasks(context);
        if self.activity_task_center.has_running_tasks() {
            context.request_repaint_after(std::time::Duration::from_millis(250));
        }
        #[cfg(windows)]
        self.app_space.poll(context, self.preferences.language);
        #[cfg(any(unix, windows))]
        self.kudu_privacy_traces_panel.poll(context);
        self.android_device_panel.poll(context);
        #[cfg(windows)]
        if let Some(success) = self.android_device_panel.take_platform_tools_history_event() {
            self.record_automation_action(
                "Install Android Platform-Tools",
                "Android",
                if success {
                    "Completed; verified local files only."
                } else {
                    "Failed or cancelled; no device action was performed."
                },
            );
        }
        #[cfg(windows)]
        if let Some(success) = self.android_device_panel.take_usb_history_event() {
            self.record_automation_action(
                "Scan Android USB devices",
                "Android",
                if success {
                    "Completed; hardware identifiers were not retained."
                } else {
                    "Failed or cancelled."
                },
            );
        }
        #[cfg(windows)]
        if let Some(success) = self.android_device_panel.take_usb_preflight_history_event() {
            self.record_automation_action(
                "Preflight Google Android USB driver",
                "Android",
                if success {
                    "Package staged and signature/device checks passed; driver not installed."
                } else {
                    "Failed or cancelled; no driver was installed."
                },
            );
        }
        #[cfg(windows)]
        if let Some(success) = self.android_device_panel.take_usb_install_history_event() {
            self.record_automation_action(
                "Install verified Android USB driver",
                "Android",
                if success {
                    "PnPUtil returned success; rescan device status to confirm the result."
                } else {
                    "Installation was cancelled or not confirmed; system changes may be partial, rescan device status."
                },
            );
        }
        if let Some(success) = self.android_device_panel.take_upstream_history_event() {
            self.record_automation_action(
                "Android CleanAD device update check",
                "Android",
                if success {
                    "Compared the official release manifest with the explicitly selected device's installed CleanAD version."
                } else {
                    "Failed."
                },
            );
        }
        if let Some(success) = self.android_device_panel.take_cleanad_update_history_event() {
            self.record_automation_action(
                "Android CleanAD device update",
                "Android",
                if success {
                    "Installed the verified official APK on the explicitly selected device and confirmed the resulting version."
                } else {
                    "The update was not confirmed; recheck the selected device version before retrying."
                },
            );
        }
        if let Some((outcome, pages, toggles)) =
            self.android_device_panel.take_ui_scan_history_event()
        {
            let detail = match outcome {
                android_device_panel::AndroidUiScanOutcome::Complete => format!(
                    "Completed: scanned {pages} screens and found {toggles} labeled toggles; labels were not persisted."
                ),
                android_device_panel::AndroidUiScanOutcome::Partial => format!(
                    "Partial: scanned {pages} screens and found {toggles} labeled toggles; labels were not persisted."
                ),
                android_device_panel::AndroidUiScanOutcome::Failed => {
                    "Failed or cancelled; page labels were not persisted.".to_owned()
                }
            };
            self.record_automation_action("Android current-page toggle scan", "Android", &detail);
        }
        if let Some(outcome) = self
            .android_device_panel
            .take_developer_shutdown_history_event()
        {
            let detail = match outcome {
                android_developer_shutdown_panel::AndroidDeveloperShutdownOutcome::Complete => {
                    "Completed; all reported debugging settings were disabled."
                }
                android_developer_shutdown_panel::AndroidDeveloperShutdownOutcome::Partial => {
                    "Partial; USB debugging state was not fully confirmed. Check the phone."
                }
                android_developer_shutdown_panel::AndroidDeveloperShutdownOutcome::Failed => {
                    "Failed or cancelled; some debugging settings may have changed. Check the phone."
                }
            };
            self.record_automation_action(
                "Close Android developer options and debugging",
                "Android",
                detail,
            );
        }
        #[cfg(windows)]
        {
            self.windows_association_restore_panel.poll(context);
            if let Some(succeeded) = self.windows_association_restore_panel.take_completed() {
                let language = self.preferences.language;
                let detail = crate::language::text(
                    language,
                    if succeeded {
                        "association_restore_history_success"
                    } else {
                        "association_restore_history_failed"
                    },
                );
                self.record_automation_action(
                    crate::language::text(language, "association_restore_title"),
                    crate::language::text(language, "association_restore_target"),
                    detail,
                );
            }
            if let Some(panel) = self.windows_software_updater_panel.as_mut() {
                panel.poll(context);
                if let Some(receipt) = panel.take_completed_update() {
                    let detail = crate::language::text(
                        self.preferences.language,
                        "software_updater_result",
                    )
                    .replace("{succeeded}", &receipt.result.succeeded.to_string())
                    .replace("{failed}", &receipt.result.failed.to_string());
                    let action = crate::language::text(
                        self.preferences.language,
                        "software_updater_title",
                    );
                    let target = crate::language::text(
                        self.preferences.language,
                        "software_updater_managers",
                    );
                    self.record_automation_action(action, target, &detail);

                    let entry = windows_software_update_history_entry(
                        receipt,
                        self.preferences.language,
                    );
                    let history = self.app_space.history_provider();
                    let (sender, receiver) = mpsc::channel();
                    std::thread::spawn(move || {
                        let result = app_core::kudu_history::KuduHistoryProvider::record(
                            history.as_ref(),
                            entry,
                        );
                        let _ = sender.send(result);
                    });
                    self.windows_software_update_history_receiver = Some(receiver);
                    self.windows_software_update_history_error = None;
                }
            }
            if let Some(result) = self
                .windows_software_update_history_receiver
                .as_ref()
                .map(|receiver| receiver.try_recv())
            {
                match result {
                    Ok(Ok(())) => {
                        self.windows_software_update_history_receiver = None;
                        self.windows_software_update_history_error = None;
                    }
                    Ok(Err(error)) => {
                        self.windows_software_update_history_receiver = None;
                        self.windows_software_update_history_error = Some(error);
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.windows_software_update_history_receiver = None;
                        self.windows_software_update_history_error = Some(String::new());
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        context.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                }
            }
        }
        #[cfg(windows)]
        self.ccleaner_rule_estimate_panel.poll(context);
        #[cfg(windows)]
        {
            self.ccleaner_rule_execution_panel.poll(context);
            if let Some((action, target, detail)) =
                self.ccleaner_rule_execution_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        #[cfg(windows)]
        {
            self.ccleaner_rule_store_panel.poll(context);
            if let Some((builtin_rules, custom_rules, rule_type_order)) =
                self.ccleaner_rule_store_panel.take_imported_rule_set()
            {
                self.ccleaner_rule_manager_panel.set_imported_rule_set(
                    builtin_rules,
                    custom_rules,
                    rule_type_order,
                );
                let (builtin_rules, custom_rules) = self.ccleaner_rule_manager_panel.rules();
                self.ccleaner_rule_estimate_panel.set_rule_set(
                    self.ccleaner_rule_manager_panel.ordered_rules(),
                    builtin_rules.len(),
                    custom_rules.len(),
                );
                self.ccleaner_rule_execution_panel.invalidate();
            }
        }
        #[cfg(windows)]
        self.ccleaner_space_usage_panel
            .poll(context, self.preferences.language);
        #[cfg(windows)]
        {
            self.ccleaner_download_organizer_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in
                self.ccleaner_download_organizer_panel.take_history_events()
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        #[cfg(windows)]
        {
            self.ccleaner_softlink_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in self
                .ccleaner_softlink_panel
                .take_history_events(self.preferences.language)
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        #[cfg(windows)]
        {
            self.ccleaner_cache_migration_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in
                self.ccleaner_cache_migration_panel.take_history_events()
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        #[cfg(windows)]
        self.kudu_leftovers_panel.poll(context);
        #[cfg(windows)]
        {
            let language = self.preferences.language;
            self.just_clean_c_drive_panel.poll(context, language);
            for (action, target, detail) in self.just_clean_c_drive_panel.take_history_events() {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        defender_ui::poll(self, context);
        yara_ui::poll(self, context);
        definition_update_ui::poll(self, context);
        combined_scan_ui::poll(self, context);
        rootkit_ui::poll(self, context);
        engine_settings_ui::poll(self, context);
        self.poll_screenshot_tasks(context);
        self.poll_startup_tasks(context);
        self.poll_linux_startup_tasks(context);
        self.poll_mac_startup_tasks(context);
        self.poll_downloads(context);
        self.poll_linux_operation(context);
        self.poll_process_termination(context);
        #[cfg(windows)]
        {
            let language = self.preferences.language;
            self.process_management_panel.poll(context, language);
            for (action, target, detail) in self.process_management_panel.take_history_events() {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        if let Some(receiver) = &self.pending_monitoring {
            match receiver.try_recv() {
                Ok(Ok(mut snapshot)) => {
                    let now = std::time::Instant::now();
                    if let (Some(previous), Some(at)) =
                        (&self.monitor_snapshot, self.monitor_snapshot_at)
                    {
                        monitoring::apply_network_rates(
                            &mut snapshot,
                            previous,
                            now.duration_since(at).as_secs_f64(),
                        );
                    }
                    let observation = self
                        .automation
                        .observe(&snapshot, memory_automation::now_millis());
                    #[cfg(target_os = "macos")]
                    if let Some(alert) = &observation.alert {
                        crate::operation_log::record(&format!(
                            "[Automation] {:?}: {}",
                            alert.level, alert.message
                        ));
                    }
                    if observation.alert.is_some() {
                        context.request_repaint();
                    }
                    if snapshot.cpu_percent.is_finite() {
                        while self.monitor_cpu_history.len() >= monitoring::RECENT_CPU_HISTORY_LIMIT
                        {
                            self.monitor_cpu_history.pop_front();
                        }
                        self.monitor_cpu_history
                            .push_back((now, snapshot.cpu_percent));
                    }
                    self.monitor_snapshot = Some(snapshot);
                    self.monitor_snapshot_at = Some(now);
                    self.pending_monitoring = None;
                    if self.automation_last_saved.elapsed() >= std::time::Duration::from_secs(30) {
                        self.persist_automation();
                    }
                    if observation.should_auto_purge {
                        self.start_memory_purge(memory_automation_ui::PurgeOrigin::Automatic);
                    }
                }
                Ok(Err(error)) => {
                    self.monitor_error = Some(error);
                    self.pending_monitoring = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.monitor_error = Some("System sampling stopped unexpectedly.".to_owned());
                    self.pending_monitoring = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        let mut purge_completion = None;
        if let Some((origin, receiver)) = &self.pending_memory_purge {
            match receiver.try_recv() {
                Ok(result) => purge_completion = Some((*origin, result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    purge_completion = Some((
                        *origin,
                        Err("Memory purge stopped unexpectedly.".to_owned()),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some((origin, result)) = purge_completion {
            self.pending_memory_purge = None;
            let action = match origin {
                memory_automation_ui::PurgeOrigin::Automatic => "Automatic Memory Purge",
                memory_automation_ui::PurgeOrigin::Manual => "Purge Memory",
            };
            let detail = result
                .as_ref()
                .map(|()| "Completed successfully.")
                .unwrap_or_else(|error| error.as_str())
                .to_owned();
            #[cfg(target_os = "macos")]
            crate::operation_log::record(&format!(
                "[Automation] {action} on System memory: {detail}"
            ));
            self.automation.record_action(
                memory_automation::now_millis(),
                action,
                "System memory",
                &detail,
            );
            if result.is_ok() {
                self.automation
                    .reserve_purge(memory_automation::now_millis());
            }
            self.persist_automation();
            self.memory_purge_notice = Some(result);
        }
        if let Some(receiver) = &self.pending_signature_update {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    let detail = report
                        .output
                        .lines()
                        .next()
                        .filter(|line| !line.trim().is_empty())
                        .unwrap_or("Official signatures updated.")
                        .to_owned();
                    self.record_automation_action(
                        "Update Security Signatures",
                        &report.database.display().to_string(),
                        &detail,
                    );
                    self.signature_update = Some(report);
                    self.pending_signature_update = None;
                }
                Ok(Err(error)) => {
                    self.record_automation_action(
                        "Update Security Signatures",
                        "ClamAV official signatures",
                        &error,
                    );
                    self.signature_update_error = Some(error);
                    self.pending_signature_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = "Signature update stopped unexpectedly.".to_owned();
                    self.record_automation_action(
                        "Update Security Signatures",
                        "ClamAV official signatures",
                        &error,
                    );
                    self.signature_update_error = Some(error);
                    self.pending_signature_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_community_signature_update {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    let detail = format!(
                        "Validated {} TwinClams files ({} bytes).",
                        report.files, report.total_bytes
                    );
                    self.record_automation_action(
                        "Update Community Security Signatures",
                        &report.database.display().to_string(),
                        &detail,
                    );
                    self.community_signature_update = Some(report);
                    self.pending_community_signature_update = None;
                }
                Ok(Err(error)) => {
                    self.record_automation_action(
                        "Update Community Security Signatures",
                        "TwinClams",
                        &error,
                    );
                    self.community_signature_update_error = Some(error);
                    self.pending_community_signature_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = "Community signature update stopped unexpectedly.".to_owned();
                    self.record_automation_action(
                        "Update Community Security Signatures",
                        "TwinClams",
                        &error,
                    );
                    self.community_signature_update_error = Some(error);
                    self.pending_community_signature_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let duplicate_progress_updates = self
            .duplicate_scan_progress
            .as_ref()
            .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in duplicate_progress_updates {
            self.report_duplicate_scan_progress(progress);
        }
        let duplicate_scan_result = self
            .pending_duplicate_scan
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match duplicate_scan_result {
            Some(Ok(Ok(report))) => {
                let cancelled = self
                    .duplicate_scan_cancel
                    .as_ref()
                    .is_some_and(archives::CancellationToken::is_cancelled);
                if cancelled {
                    let summary = language::text(
                        self.preferences.language,
                        "cleanup_activity_duplicate_scan_cancelled",
                    )
                    .to_owned();
                    self.finish_duplicate_activity(
                        app_core::status::OperationStatus::Cancelled,
                        summary.clone(),
                    );
                    self.duplicate_error = Some(summary);
                } else {
                    let status = if report.hash_failures > 0 || report.skipped_directories > 0 {
                        app_core::status::OperationStatus::Partial
                    } else {
                        app_core::status::OperationStatus::Success
                    };
                    let summary = language::text(
                        self.preferences.language,
                        "cleanup_activity_duplicate_scan_summary",
                    )
                    .replace("{groups}", &report.total_groups.to_string())
                    .replace("{files}", &report.scanned_files.to_string())
                    .replace("{skipped}", &report.skipped_directories.to_string())
                    .replace("{errors}", &report.hash_failures.to_string());
                    self.finish_duplicate_activity(status, summary);
                    self.duplicate_report = Some(report);
                }
                self.pending_duplicate_scan = None;
                self.duplicate_scan_progress = None;
                self.duplicate_scan_cancel = None;
            }
            Some(Ok(Err(cleanup::DuplicateScanError::Cancelled))) => {
                let cancelled = language::text(
                    self.preferences.language,
                    "cleanup_activity_duplicate_scan_cancelled",
                )
                .to_owned();
                self.finish_duplicate_activity(
                    app_core::status::OperationStatus::Cancelled,
                    cancelled.clone(),
                );
                self.duplicate_error = Some(cancelled);
                self.pending_duplicate_scan = None;
                self.duplicate_scan_progress = None;
                self.duplicate_scan_cancel = None;
            }
            Some(Ok(Err(cleanup::DuplicateScanError::Failed(error)))) => {
                if let Some(activity) = self.duplicate_activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(&error));
                }
                self.finish_duplicate_activity(
                    app_core::status::OperationStatus::Failure,
                    language::text(
                        self.preferences.language,
                        "cleanup_activity_duplicate_failed",
                    )
                    .to_owned(),
                );
                self.duplicate_error = Some(error);
                self.pending_duplicate_scan = None;
                self.duplicate_scan_progress = None;
                self.duplicate_scan_cancel = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let cancelled = self
                    .duplicate_scan_cancel
                    .as_ref()
                    .is_some_and(archives::CancellationToken::is_cancelled);
                let status = if cancelled {
                    app_core::status::OperationStatus::Cancelled
                } else {
                    app_core::status::OperationStatus::Failure
                };
                let message_key = if cancelled {
                    "cleanup_activity_duplicate_scan_cancelled"
                } else {
                    "cleanup_activity_duplicate_failed"
                };
                let message = language::text(self.preferences.language, message_key).to_owned();
                if let Some(activity) = self.duplicate_activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(&message));
                }
                self.finish_duplicate_activity(status, message.clone());
                self.duplicate_error = Some(message);
                self.pending_duplicate_scan = None;
                self.duplicate_scan_progress = None;
                self.duplicate_scan_cancel = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
        let duplicate_trash_result = self
            .pending_duplicate_trash
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match duplicate_trash_result {
            Some(Ok(result)) => {
                let system_drive_blocked = matches!(
                    result.as_ref(),
                    Err(error) if error.as_str() == cleanup::DUPLICATE_SYSTEM_DRIVE_BLOCKED
                );
                let system_drive_unknown = matches!(
                    result.as_ref(),
                    Err(error) if error.as_str() == cleanup::DUPLICATE_SYSTEM_DRIVE_UNKNOWN
                );
                let result = result.map_err(|error| match error.as_str() {
                    cleanup::DUPLICATE_SYSTEM_DRIVE_BLOCKED => language::text(
                        self.preferences.language,
                        "cleanup_duplicate_system_drive_protected",
                    )
                    .to_owned(),
                    cleanup::DUPLICATE_SYSTEM_DRIVE_UNKNOWN => language::text(
                        self.preferences.language,
                        "cleanup_duplicate_system_drive_unknown",
                    )
                    .to_owned(),
                    _ => error,
                });
                let succeeded = result.is_ok();
                let (status, summary) = if succeeded {
                    (
                        app_core::status::OperationStatus::Success,
                        language::text(
                            self.preferences.language,
                            "cleanup_activity_duplicate_trash_succeeded",
                        )
                        .replace("{trash}", cleanup::trash_name()),
                    )
                } else if system_drive_blocked {
                    (
                        app_core::status::OperationStatus::Skipped,
                        language::text(
                            self.preferences.language,
                            "cleanup_duplicate_system_drive_protected",
                        )
                        .to_owned(),
                    )
                } else if system_drive_unknown {
                    (
                        app_core::status::OperationStatus::Skipped,
                        language::text(
                            self.preferences.language,
                            "cleanup_duplicate_system_drive_unknown",
                        )
                        .to_owned(),
                    )
                } else {
                    (
                        app_core::status::OperationStatus::Failure,
                        language::text(
                            self.preferences.language,
                            "cleanup_activity_duplicate_failed",
                        )
                        .to_owned(),
                    )
                };
                if let Some(activity) = self.duplicate_activity.as_ref() {
                    let detail = result
                        .as_ref()
                        .map(String::as_str)
                        .unwrap_or_else(|error| error.as_str());
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(detail));
                }
                self.finish_duplicate_activity(status, summary);
                self.record_cleanup_action(&result);
                self.duplicate_trash_notice = Some(result);
                self.pending_duplicate_trash = None;
                if succeeded {
                    self.start_duplicate_scan(self.preferences.language);
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = format!(
                    "Moving duplicate to {} stopped unexpectedly.",
                    cleanup::trash_name()
                );
                if let Some(activity) = self.duplicate_activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(&error));
                }
                self.finish_duplicate_activity(
                    app_core::status::OperationStatus::Failure,
                    language::text(
                        self.preferences.language,
                        "cleanup_activity_duplicate_failed",
                    )
                    .to_owned(),
                );
                self.record_cleanup_action(&Err(error.clone()));
                self.duplicate_trash_notice = Some(Err(error));
                self.pending_duplicate_trash = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
        let empty_folder_progress_updates = self
            .empty_folder_scan_progress
            .as_ref()
            .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in empty_folder_progress_updates {
            self.report_empty_folder_scan_progress(progress);
        }
        if let Some(receiver) = &self.pending_empty_folder_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    let cancelled = self
                        .empty_folder_scan_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    if cancelled {
                        let summary = language::text(
                            self.preferences.language,
                            "cleanup_activity_empty_folder_scan_cancelled",
                        )
                        .to_owned();
                        self.finish_empty_folder_activity(
                            app_core::status::OperationStatus::Cancelled,
                            summary.clone(),
                        );
                        self.empty_folder_error = Some(summary);
                    } else {
                        let status = if report.skipped_directories > 0 {
                            app_core::status::OperationStatus::Partial
                        } else {
                            app_core::status::OperationStatus::Success
                        };
                        let summary = language::text(
                            self.preferences.language,
                            "cleanup_activity_empty_folder_scan_summary",
                        )
                        .replace("{count}", &report.total_count.to_string())
                        .replace("{skipped}", &report.skipped_directories.to_string());
                        self.finish_empty_folder_activity(status, summary);
                        self.empty_folder_report = Some(report);
                    }
                    self.pending_empty_folder_scan = None;
                    self.empty_folder_scan_progress = None;
                    self.empty_folder_scan_cancel = None;
                }
                Ok(Err(cleanup::EmptyFolderScanError::Cancelled)) => {
                    let cancelled = language::text(
                        self.preferences.language,
                        "cleanup_activity_empty_folder_scan_cancelled",
                    )
                    .to_owned();
                    self.finish_empty_folder_activity(
                        app_core::status::OperationStatus::Cancelled,
                        cancelled.clone(),
                    );
                    self.empty_folder_error = Some(cancelled);
                    self.pending_empty_folder_scan = None;
                    self.empty_folder_scan_progress = None;
                    self.empty_folder_scan_cancel = None;
                }
                Ok(Err(cleanup::EmptyFolderScanError::Failed(error))) => {
                    if let Some(activity) = self.empty_folder_activity.as_ref() {
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(&error));
                    }
                    self.finish_empty_folder_activity(
                        app_core::status::OperationStatus::Failure,
                        language::text(
                            self.preferences.language,
                            "cleanup_activity_empty_folder_scan_failed",
                        )
                        .to_owned(),
                    );
                    self.empty_folder_error = Some(error);
                    self.pending_empty_folder_scan = None;
                    self.empty_folder_scan_progress = None;
                    self.empty_folder_scan_cancel = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let cancelled = self
                        .empty_folder_scan_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    let status = if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else {
                        app_core::status::OperationStatus::Failure
                    };
                    let message_key = if cancelled {
                        "cleanup_activity_empty_folder_scan_cancelled"
                    } else {
                        "cleanup_activity_empty_folder_scan_failed"
                    };
                    let message = language::text(self.preferences.language, message_key).to_owned();
                    if let Some(activity) = self.empty_folder_activity.as_ref() {
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(&message));
                    }
                    self.finish_empty_folder_activity(
                        status,
                        message.clone(),
                    );
                    self.empty_folder_error = Some(message);
                    self.pending_empty_folder_scan = None;
                    self.empty_folder_scan_progress = None;
                    self.empty_folder_scan_cancel = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_empty_folder_trash {
            match receiver.try_recv() {
                Ok(result) => {
                    let succeeded = result.is_ok();
                    let (status, summary_key) = if succeeded {
                        (
                            app_core::status::OperationStatus::Success,
                            "cleanup_activity_empty_folder_trash_succeeded",
                        )
                    } else {
                        (
                            app_core::status::OperationStatus::Failure,
                            "cleanup_activity_empty_folder_trash_failed",
                        )
                    };
                    let summary = language::text(self.preferences.language, summary_key)
                        .replace("{trash}", cleanup::trash_name());
                    if let Some(activity) = self.empty_folder_activity.as_ref() {
                        let detail = result
                            .as_ref()
                            .map(String::as_str)
                            .unwrap_or_else(|error| error.as_str());
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(detail));
                    }
                    self.finish_empty_folder_activity(status, summary);
                    self.record_cleanup_action(&result);
                    self.empty_folder_trash_notice = Some(result);
                    self.pending_empty_folder_trash = None;
                    if succeeded {
                        self.start_empty_folder_scan();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = "Moving folder to Trash stopped unexpectedly.".to_owned();
                    if let Some(activity) = self.empty_folder_activity.as_ref() {
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(&error));
                    }
                    self.finish_empty_folder_activity(
                        app_core::status::OperationStatus::Unknown,
                        language::text(
                            self.preferences.language,
                            "cleanup_activity_empty_folder_trash_unknown",
                        )
                        .to_owned(),
                    );
                    self.record_cleanup_action(&Err(error.clone()));
                    self.empty_folder_trash_notice = Some(Err(error));
                    self.pending_empty_folder_trash = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_orphan_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    self.orphan_report = Some(report);
                    self.pending_orphan_scan = None;
                }
                Ok(Err(error)) => {
                    self.orphan_error = Some(error);
                    self.pending_orphan_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.orphan_error =
                        Some("macOS leftover scan stopped unexpectedly.".to_owned());
                    self.pending_orphan_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_orphan_trash {
            match receiver.try_recv() {
                Ok(result) => {
                    let succeeded = result.is_ok();
                    self.record_cleanup_action(&result);
                    self.orphan_trash_notice = Some(result);
                    self.pending_orphan_trash = None;
                    if succeeded {
                        self.start_orphan_scan();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = "Moving macOS leftover to Trash stopped unexpectedly.".to_owned();
                    let result = Err(error.clone());
                    self.record_cleanup_action(&result);
                    self.orphan_trash_notice = Some(result);
                    self.pending_orphan_trash = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_large_file_trash {
            match receiver.try_recv() {
                Ok(result) => {
                    let succeeded = result.is_ok();
                    self.record_cleanup_action(&result);
                    self.large_file_trash_notice = Some(result);
                    self.pending_large_file_trash = None;
                    if succeeded {
                        self.start_large_file_scan();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = format!(
                        "Moving file to {} stopped unexpectedly.",
                        cleanup::trash_name()
                    );
                    self.record_cleanup_action(&Err(error.clone()));
                    self.large_file_trash_notice = Some(Err(error));
                    self.pending_large_file_trash = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        let large_file_progress_updates = self
            .large_file_scan_progress
            .as_ref()
            .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in large_file_progress_updates {
            self.report_large_file_scan_progress(progress);
        }
        if let Some(receiver) = &self.pending_cleanup_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    let cancelled = self
                        .large_file_scan_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    if cancelled {
                        let summary = language::text(
                            self.preferences.language,
                            "cleanup_activity_large_file_scan_cancelled",
                        )
                        .to_owned();
                        self.finish_large_file_activity(
                            app_core::status::OperationStatus::Cancelled,
                            summary.clone(),
                        );
                        self.cleanup_error = Some(summary);
                    } else {
                        let status = if report.skipped_directories > 0 {
                            app_core::status::OperationStatus::Partial
                        } else {
                            app_core::status::OperationStatus::Success
                        };
                        let summary = language::text(
                            self.preferences.language,
                            "cleanup_activity_large_file_scan_summary",
                        )
                        .replace("{count}", &report.matching_count.to_string())
                        .replace("{skipped}", &report.skipped_directories.to_string());
                        self.finish_large_file_activity(status, summary);
                        if report.disk_profile.requested_path == self.cleanup_path.trim() {
                            self.large_file_profile_error = report.disk_profile.cache_warning.clone();
                            if let Some(warning) = &report.disk_profile.cache_warning {
                                self.activity_task_handle.record_sampled_session_error(
                                    "Cleaner Plus disk scan cache",
                                    warning,
                                    3,
                                );
                            }
                        }
                        self.large_file_disk_profile = Some(report.disk_profile.clone());
                        self.cleanup_report = Some(report);
                    }
                    self.pending_cleanup_scan = None;
                    self.large_file_scan_progress = None;
                    self.large_file_scan_cancel = None;
                }
                Ok(Err(cleanup::LargeFileScanError::Cancelled)) => {
                    let cancelled = language::text(
                        self.preferences.language,
                        "cleanup_activity_large_file_scan_cancelled",
                    )
                    .to_owned();
                    self.finish_large_file_activity(
                        app_core::status::OperationStatus::Cancelled,
                        cancelled.clone(),
                    );
                    self.cleanup_error = Some(cancelled);
                    self.pending_cleanup_scan = None;
                    self.large_file_scan_progress = None;
                    self.large_file_scan_cancel = None;
                }
                Ok(Err(cleanup::LargeFileScanError::Failed(error))) => {
                    let cancelled = self
                        .large_file_scan_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    if cancelled {
                        let summary = language::text(
                            self.preferences.language,
                            "cleanup_activity_large_file_scan_cancelled",
                        )
                        .to_owned();
                        self.finish_large_file_activity(
                            app_core::status::OperationStatus::Cancelled,
                            summary.clone(),
                        );
                        self.cleanup_error = Some(summary);
                    } else {
                        self.finish_large_file_activity(
                            app_core::status::OperationStatus::Failure,
                            language::text(
                                self.preferences.language,
                                "cleanup_activity_large_file_scan_failed",
                            )
                            .to_owned(),
                        );
                        self.cleanup_error = Some(error);
                    }
                    self.pending_cleanup_scan = None;
                    self.large_file_scan_progress = None;
                    self.large_file_scan_cancel = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let cancelled = self
                        .large_file_scan_cancel
                        .as_ref()
                        .is_some_and(archives::CancellationToken::is_cancelled);
                    let status = if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else {
                        app_core::status::OperationStatus::Failure
                    };
                    let message_key = if cancelled {
                        "cleanup_activity_large_file_scan_cancelled"
                    } else {
                        "cleanup_activity_large_file_scan_failed"
                    };
                    let message = language::text(self.preferences.language, message_key).to_owned();
                    self.finish_large_file_activity(status, message.clone());
                    self.cleanup_error = Some(message);
                    self.pending_cleanup_scan = None;
                    self.large_file_scan_progress = None;
                    self.large_file_scan_cancel = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some((requested_path, receiver)) = &self.pending_large_file_profile_refresh {
            let request_is_current = requested_path.trim() == self.cleanup_path.trim();
            match receiver.try_recv() {
                Ok(Ok(profile)) => {
                    if request_is_current {
                        self.large_file_profile_error = profile.cache_warning.clone();
                        if let Some(warning) = &profile.cache_warning {
                            self.activity_task_handle.record_sampled_session_error(
                                "Cleaner Plus disk scan cache",
                                warning,
                                3,
                            );
                        }
                        self.large_file_disk_profile = Some(profile);
                    }
                    self.pending_large_file_profile_refresh = None;
                }
                Ok(Err(error)) => {
                    if request_is_current {
                        self.large_file_profile_error = Some(error);
                    }
                    self.pending_large_file_profile_refresh = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if request_is_current {
                        self.large_file_profile_error =
                            Some("Disk type detection stopped unexpectedly.".to_owned());
                    }
                    self.pending_large_file_profile_refresh = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_scan {
            match receiver.try_recv() {
                Ok(report) => {
                    self.applications = report.applications;
                    self.application_scan_skipped = report.skipped;
                    self.pending_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending_scan = None,
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(receiver) = &self.pending_sparkle_check {
            match receiver.try_recv() {
                Ok(report) => {
                    self.finish_sparkle_check_activity(&report);
                    self.sparkle_check_report = Some(report);
                    self.pending_sparkle_check = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let report = sparkle_updates::SparkleCheckReport {
                        checked: 0,
                        current: 0,
                        failed: 1,
                        skipped: 0,
                        errors: vec!["Sparkle update check stopped unexpectedly.".to_owned()],
                        updates: Vec::new(),
                    };
                    self.finish_sparkle_check_activity(&report);
                    self.sparkle_check_report = Some(report);
                    self.pending_sparkle_check = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(receiver) = &self.pending_homebrew_cask_update {
            match receiver.try_recv() {
                Ok(report) => {
                    self.finish_homebrew_cask_activity(&report);
                    self.homebrew_cask_update_report = Some(report);
                    self.pending_homebrew_cask_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let report = homebrew_cask_updates::CaskUpdateReport {
                        failed: 1,
                        errors: vec![
                            "Homebrew Cask update check stopped unexpectedly.".to_owned()
                        ],
                        ..homebrew_cask_updates::CaskUpdateReport::default()
                    };
                    self.finish_homebrew_cask_activity(&report);
                    self.homebrew_cask_update_report = Some(report);
                    self.pending_homebrew_cask_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(receiver) = &self.pending_app_store_update {
            match receiver.try_recv() {
                Ok(report) => {
                    self.app_store_update_report = Some(report);
                    self.pending_app_store_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app_store_update_report = Some(app_store_updates::AppStoreCheckReport {
                        failed: 1,
                        errors: vec!["App Store update check stopped unexpectedly.".to_owned()],
                        ..app_store_updates::AppStoreCheckReport::default()
                    });
                    self.pending_app_store_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_ports {
            match receiver.try_recv() {
                Ok(Ok(inventory)) => {
                    self.ports = inventory.ports;
                    let queued_before_refresh = self.install_queue.len();
                    self.install_queue
                        .retain(|name| !self.ports.iter().any(|port| &port.name == name));
                    if self.install_queue.len() != queued_before_refresh {
                        self.install_queue_error =
                            macports_install_queue::save(&self.install_queue).err();
                        self.install_queue_notice = None;
                    }
                    if self.running_install_queue {
                        if self.install_queue.is_empty()
                            && matches!(self.operation_notice.as_ref(), Some(Ok(_)))
                        {
                            self.operation_notice = Some(Ok(format!(
                                "Installed {queued_before_refresh} queued MacPorts ports; inventory verified."
                            )));
                        } else if matches!(self.operation_notice.as_ref(), Some(Ok(_))) {
                            self.operation_notice = Some(Err(format!(
                                "MacPorts install command completed, but {} queued ports are not in the installed inventory: {}",
                                self.install_queue.len(),
                                self.install_queue.join(", ")
                            )));
                        }
                        self.running_install_queue = false;
                    }
                    self.update_error = inventory.update_error;
                    self.pending_ports = None;
                }
                Ok(Err(error)) => {
                    if self.running_install_queue {
                        let previous = self
                            .operation_notice
                            .as_ref()
                            .and_then(|result| result.as_ref().err());
                        self.operation_notice = Some(Err(match previous {
                            Some(command_error) => format!(
                                "{command_error} Could not verify queued installation: {error}"
                            ),
                            None => format!("Could not verify queued installation: {error}"),
                        }));
                        self.running_install_queue = false;
                    }
                    self.ports_error = Some(error);
                    self.pending_ports = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if self.running_install_queue {
                        let previous = self
                            .operation_notice
                            .as_ref()
                            .and_then(|result| result.as_ref().err());
                        self.operation_notice = Some(Err(match previous {
                            Some(command_error) => format!("{command_error} Could not verify queued installation: inventory task stopped unexpectedly."),
                            None => "Could not verify queued installation: inventory task stopped unexpectedly.".to_owned(),
                        }));
                        self.running_install_queue = false;
                    }
                    self.ports_error = Some("MacPorts inventory stopped unexpectedly.".to_owned());
                    self.pending_ports = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew {
            match receiver.try_recv() {
                Ok(Ok(packages)) => {
                    let installed = packages
                        .iter()
                        .map(|package| (package.kind, package.name.clone()))
                        .collect::<BTreeSet<_>>();
                    self.brew_selected_packages
                        .retain(|package| installed.contains(package));
                    self.brew_packages = packages;
                    self.pending_brew = None;
                }
                Ok(Err(error)) => {
                    self.brew_error = Some(error);
                    self.pending_brew = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.brew_error = Some("Homebrew inventory stopped unexpectedly.".to_owned());
                    self.pending_brew = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_prepare {
            match receiver.try_recv() {
                Ok(Ok(executable)) => {
                    self.brew_loaded = false;
                    self.brew_error = None;
                    self.brew_notice = Some(Ok(format!(
                        "Homebrew is ready at {}.",
                        executable.display()
                    )));
                    self.pending_brew_prepare = None;
                }
                Ok(Err(error)) => {
                    self.brew_notice = Some(Err(error));
                    self.pending_brew_prepare = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.brew_notice =
                        Some(Err("Homebrew preparation stopped unexpectedly.".to_owned()));
                    self.pending_brew_prepare = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_linux_search {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.linux_results = results;
                    self.pending_linux_search = None;
                }
                Ok(Err(error)) => {
                    self.linux_search_error = Some(error);
                    self.pending_linux_search = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.linux_search_error =
                        Some("Linux package search stopped unexpectedly.".to_owned());
                    self.pending_linux_search = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_linux_packages {
            match receiver.try_recv() {
                Ok(Ok(inventory)) => {
                    self.linux_inventory = Some(inventory);
                    self.pending_linux_packages = None;
                }
                Ok(Err(error)) => {
                    self.linux_error = Some(error);
                    self.pending_linux_packages = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.linux_error = Some("Linux package query stopped unexpectedly.".to_owned());
                    self.pending_linux_packages = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_windows_updates {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    self.windows_updates = Some(report);
                    self.pending_windows_updates = None;
                }
                Ok(Err(error)) => {
                    self.windows_updates_error = Some(error);
                    self.pending_windows_updates = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.windows_updates_error =
                        Some("WinGet scan stopped unexpectedly.".to_owned());
                    self.pending_windows_updates = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_windows_update {
            match receiver.try_recv() {
                Ok(result) => {
                    let succeeded = result.is_ok();
                    self.windows_update_notice = Some(result);
                    self.pending_windows_update = None;
                    self.running_windows_update = None;
                    if succeeded {
                        self.refresh_windows_updates();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.windows_update_notice =
                        Some(Err("WinGet update stopped unexpectedly.".to_owned()));
                    self.pending_windows_update = None;
                    self.running_windows_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_windows_package_action {
            match receiver.try_recv() {
                Ok(result) => {
                    self.windows_update_notice = Some(result);
                    self.pending_windows_package_action = None;
                    self.running_windows_package_action = None;
                    self.refresh_windows_updates();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.windows_update_notice = Some(Err(
                        "Windows package operation stopped unexpectedly; refreshing inventory."
                            .to_owned(),
                    ));
                    self.pending_windows_package_action = None;
                    self.running_windows_package_action = None;
                    self.refresh_windows_updates();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_defender_status {
            match receiver.try_recv() {
                Ok(status) => {
                    self.defender_status = Some(status);
                    self.pending_defender_status = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.defender_status =
                        Some(app_core::defender_status::DefenderStatus::Unavailable {
                            reason: "Microsoft Defender status query stopped unexpectedly."
                                .to_owned(),
                        });
                    self.pending_defender_status = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_search {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.brew_results = results;
                    self.pending_brew_search = None;
                }
                Ok(Err(error)) => {
                    self.brew_search_error = Some(error);
                    self.pending_brew_search = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.brew_search_error =
                        Some("Homebrew search stopped unexpectedly.".to_owned());
                    self.pending_brew_search = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_operation {
            match receiver.try_recv() {
                Ok(result) => {
                    self.finish_brew_operation_activity(result.is_ok());
                    #[cfg(target_os = "macos")]
                    let refresh_cask_updates = self
                        .running_brew_operation
                        .as_ref()
                        .is_some_and(|operation| operation.greedy);
                    self.brew_notice = Some(result);
                    self.pending_brew_operation = None;
                    self.running_brew_operation = None;
                    self.refresh_brew();
                    #[cfg(target_os = "macos")]
                    if refresh_cask_updates {
                        self.check_homebrew_cask_updates();
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_brew_operation_activity(false);
                    #[cfg(target_os = "macos")]
                    let refresh_cask_updates = self
                        .running_brew_operation
                        .as_ref()
                        .is_some_and(|operation| operation.greedy);
                    self.brew_notice =
                        Some(Err("Homebrew operation stopped unexpectedly.".to_owned()));
                    self.pending_brew_operation = None;
                    self.running_brew_operation = None;
                    self.refresh_brew();
                    #[cfg(target_os = "macos")]
                    if refresh_cask_updates {
                        self.check_homebrew_cask_updates();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_batch {
            match receiver.try_recv() {
                Ok(result) => {
                    self.finish_brew_operation_activity(result.is_ok());
                    self.brew_notice = Some(result);
                    self.pending_brew_batch = None;
                    self.running_brew_batch = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_brew_operation_activity(false);
                    self.brew_notice = Some(Err(
                        "Homebrew batch upgrade stopped unexpectedly.".to_owned()
                    ));
                    self.pending_brew_batch = None;
                    self.running_brew_batch = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_uninstall {
            match receiver.try_recv() {
                Ok(result) => {
                    self.finish_brew_operation_activity(result.is_ok());
                    self.brew_notice = Some(result);
                    self.pending_brew_uninstall = None;
                    self.running_brew_uninstall = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_brew_operation_activity(false);
                    self.brew_notice = Some(Err(
                        "Homebrew batch uninstall stopped unexpectedly.".to_owned()
                    ));
                    self.pending_brew_uninstall = None;
                    self.running_brew_uninstall = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_brew_update {
            match receiver.try_recv() {
                Ok(result) => {
                    self.finish_brew_update_activity(result.is_ok());
                    self.brew_notice = Some(result);
                    self.pending_brew_update = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish_brew_update_activity(false);
                    self.brew_notice = Some(Err(
                        "Homebrew metadata update stopped unexpectedly.".to_owned()
                    ));
                    self.pending_brew_update = None;
                    self.refresh_brew();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_mas_operation {
            match receiver.try_recv() {
                Ok(result) => {
                    self.mas_notice = Some(result);
                    self.pending_mas_operation = None;
                    self.running_mas_operation = None;
                    self.refresh_mas();
                    self.refresh_applications();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.mas_notice =
                        Some(Err("App Store operation stopped unexpectedly.".to_owned()));
                    self.pending_mas_operation = None;
                    self.running_mas_operation = None;
                    self.refresh_mas();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_mas {
            match receiver.try_recv() {
                Ok(Ok(inventory)) => {
                    self.mas_inventory = Some(inventory);
                    self.pending_mas = None;
                }
                Ok(Err(error)) => {
                    self.mas_error = Some(error);
                    self.pending_mas = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.mas_error = Some("App Store inventory stopped unexpectedly.".to_owned());
                    self.pending_mas = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_app_store {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.app_store_results = results;
                    self.pending_app_store = None;
                }
                Ok(Err(error)) => {
                    self.app_store_error = Some(error);
                    self.pending_app_store = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app_store_error =
                        Some("App Store search stopped unexpectedly.".to_owned());
                    self.pending_app_store = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_catalog {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.catalog_results = results;
                    self.pending_catalog = None;
                }
                Ok(Err(error)) => {
                    self.catalog_error = Some(error);
                    self.pending_catalog = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.catalog_error = Some("MacPorts search stopped unexpectedly.".to_owned());
                    self.pending_catalog = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        let mut malware_marker_completion = None;
        if let Some(receiver) = &self.pending_malware_marker_scan {
            match receiver.try_recv() {
                Ok(result) => malware_marker_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    malware_marker_completion = Some(Err(
                        "Known malware path-marker scan stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = malware_marker_completion {
            self.pending_malware_marker_scan = None;
            match result {
                Ok(report) => {
                    let detail = format!(
                        "Visited {} entries; {} possible marker matches{}.",
                        report.scanned_entries,
                        report.findings.len(),
                        if report.truncated {
                            "; safety limit reached"
                        } else {
                            ""
                        }
                    );
                    self.record_automation_action(
                        "Known Malware Marker Scan",
                        "macOS paths",
                        &detail,
                    );
                    self.malware_marker_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(
                        "Known Malware Marker Scan",
                        "macOS paths",
                        &error,
                    );
                    self.malware_marker_error = Some(error);
                }
            }
        }
        let mut process_visibility_completion = None;
        if let Some(receiver) = &self.pending_process_visibility_scan {
            match receiver.try_recv() {
                Ok(result) => process_visibility_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    process_visibility_completion = Some(Err(
                        "Process visibility cross-check stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = process_visibility_completion {
            self.pending_process_visibility_scan = None;
            match result {
                Ok(report) => {
                    let detail = format!(
                        "Compared /bin/ps and proc_listallpids ({} vs {} PIDs); {} persistent mismatch(es){}.",
                        report.ps_process_count,
                        report.libproc_process_count,
                        report.findings.len(),
                        if report.truncated { "; findings truncated" } else { "" }
                    );
                    self.record_automation_action(
                        "Process Visibility Cross-check",
                        "macOS process list",
                        &detail,
                    );
                    self.process_visibility_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(
                        "Process Visibility Cross-check",
                        "macOS process list",
                        &error,
                    );
                    self.process_visibility_error = Some(error);
                }
            }
        }
        let mut network_process_completion = None;
        if let Some(receiver) = &self.pending_network_process_scan {
            match receiver.try_recv() {
                Ok(result) => network_process_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    network_process_completion = Some(Err(
                        "Unsigned network-process check stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = network_process_completion {
            self.pending_network_process_scan = None;
            match result {
                Ok(report) => {
                    let detail = format!(
                        "Checked code signatures for {} of {} established TCP process(es); {} review finding(s), {} skipped{}.",
                        report.signatures_checked,
                        report.active_tcp_processes,
                        report.findings.len(),
                        report.skipped_processes,
                        if report.truncated { "; scan limits reached" } else { "" }
                    );
                    self.record_automation_action(
                        "Unsigned Network Process Check",
                        "macOS established TCP processes",
                        &detail,
                    );
                    self.network_process_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(
                        "Unsigned Network Process Check",
                        "macOS established TCP processes",
                        &error,
                    );
                    self.network_process_error = Some(error);
                }
            }
        }
        let mut permission_audit_completion = None;
        if let Some(receiver) = &self.pending_permission_audit {
            match receiver.try_recv() {
                Ok(result) => permission_audit_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    permission_audit_completion = Some(Err(
                        "Sensitive permission audit stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = permission_audit_completion {
            self.pending_permission_audit = None;
            match result {
                Ok(report) => {
                    let detail = format!(
                        "Read {} sensitive permission grant(s) and reviewed {} app(s); {} item(s) need review{}.",
                        report.permission_records,
                        report.applications_reviewed,
                        report.findings.len(),
                        if report.truncated { "; scan limits reached" } else { "" }
                    );
                    self.record_automation_action(
                        "Sensitive Permission Audit",
                        "macOS TCC database",
                        &detail,
                    );
                    self.permission_audit_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(
                        "Sensitive Permission Audit",
                        "macOS TCC database",
                        &error,
                    );
                    self.permission_audit_error = Some(error);
                }
            }
        }
        let mut machunt_audit_completion = None;
        if let Some(receiver) = &self.pending_machunt_audit {
            match receiver.try_recv() {
                Ok(result) => machunt_audit_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    machunt_audit_completion =
                        Some(Err("Machunt audit stopped unexpectedly.".to_owned()));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = machunt_audit_completion {
            self.pending_machunt_audit = None;
            match result {
                Ok(report) => {
                    let deep_log_status = if report.deep_log_requested {
                        if report.deep_log_incomplete {
                            "; 12-hour unified-log triage incomplete"
                        } else {
                            "; included 12-hour unified-log triage"
                        }
                    } else {
                        ""
                    };
                    let detail = format!(
                        "Machunt scored {} ({}); {} mapped finding(s){}{}.",
                        report
                            .score
                            .map(|score| score.to_string())
                            .unwrap_or_else(|| "unknown".to_owned()),
                        report.grade.as_deref().unwrap_or("no grade"),
                        report.findings.len(),
                        if report.truncated {
                            "; findings truncated"
                        } else {
                            ""
                        },
                        deep_log_status
                    );
                    self.record_automation_action("Machunt System Audit", "macOS", &detail);
                    self.machunt_audit_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action("Machunt System Audit", "macOS", &error);
                    self.machunt_audit_error = Some(error);
                }
            }
        }
        let mut launch_item_audit_completion = None;
        if let Some(receiver) = &self.pending_launch_item_audit {
            match receiver.try_recv() {
                Ok(result) => launch_item_audit_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    launch_item_audit_completion = Some(Err(
                        "Launch-item signature audit stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = launch_item_audit_completion {
            self.pending_launch_item_audit = None;
            match result {
                Ok(report) => {
                    let detail = format!(
                        "Reviewed {} launch items and checked {} executable signatures; {} finding(s), {} skipped item(s){}.",
                        report.launch_items_reviewed,
                        report.signatures_checked,
                        report.findings.len(),
                        report.skipped_items,
                        if report.truncated {
                            "; scan limits reached"
                        } else {
                            ""
                        }
                    );
                    self.record_automation_action(
                        "Launch Item Signature Audit",
                        "macOS LaunchAgents and LaunchDaemons",
                        &detail,
                    );
                    self.launch_item_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(
                        "Launch Item Signature Audit",
                        "macOS LaunchAgents and LaunchDaemons",
                        &error,
                    );
                    self.launch_item_audit_error = Some(error);
                }
            }
        }
        let mut composite_security_completion = None;
        if let Some(receiver) = &self.pending_composite_security_scan {
            match receiver.try_recv() {
                Ok(result) => composite_security_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    composite_security_completion = Some(Err(
                        "BeagleX composite security audit stopped unexpectedly.".to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = composite_security_completion {
            self.pending_composite_security_scan = None;
            let scheduled = self.composite_security_scheduled;
            let action = if scheduled {
                "Scheduled BeagleX Composite Audit"
            } else {
                "BeagleX Composite Audit"
            };
            self.automation.last_beaglex_scan_at_millis = Some(memory_automation::now_millis());
            match result {
                Ok(report) => {
                    let incomplete = report
                        .sections
                        .iter()
                        .filter(|section| section.status != "complete")
                        .count();
                    let detail = format!(
                        "{} check section(s), {} review finding(s), {} incomplete section(s){}.",
                        report.sections.len(),
                        report.findings.len(),
                        incomplete,
                        if report.truncated {
                            "; result limits reached"
                        } else {
                            ""
                        }
                    );
                    self.record_automation_action(action, "macOS", &detail);
                    self.composite_security_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action(action, "macOS", &error);
                    self.composite_security_error = Some(error);
                }
            }
            self.composite_security_scheduled = false;
            self.persist_automation();
        }
        if let Some(receiver) = &self.pending_security_scan {
            match receiver.try_recv() {
                Ok(result) => {
                    let scheduled = self.security_scan_scheduled;
                    let action = if scheduled {
                        "Scheduled ClamAV Scan"
                    } else {
                        "Security Scan"
                    };
                    if scheduled {
                        self.automation.last_security_scan_at_millis =
                            Some(memory_automation::now_millis());
                    }
                    match result {
                        Ok(report) => {
                            let detail = format!(
                                "Scanned {} files; {} infected{}.",
                                report.summary.scanned_files,
                                report.summary.infected_files,
                                if report.signatures_outdated {
                                    "; signatures are outdated"
                                } else {
                                    ""
                                }
                            );
                            self.record_automation_action(action, &report.target, &detail);
                            self.scan_report = Some(report);
                        }
                        Err(error) => {
                            let target = self
                                .security_scan_target
                                .take()
                                .unwrap_or_else(|| "Selected target".to_owned());
                            self.record_automation_action(action, &target, &error);
                            self.scan_error = Some(error);
                        }
                    }
                    self.security_scan_target = None;
                    self.security_scan_scheduled = false;
                    self.pending_security_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let scheduled = self.security_scan_scheduled;
                    if scheduled {
                        self.automation.last_security_scan_at_millis =
                            Some(memory_automation::now_millis());
                    }
                    let error = "ClamAV scan stopped unexpectedly.".to_owned();
                    let target = self
                        .security_scan_target
                        .take()
                        .unwrap_or_else(|| "Selected target".to_owned());
                    self.record_automation_action(
                        if scheduled {
                            "Scheduled ClamAV Scan"
                        } else {
                            "Security Scan"
                        },
                        &target,
                        &error,
                    );
                    self.scan_error = Some(error);
                    self.security_scan_scheduled = false;
                    self.pending_security_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        let mut quarantine_completion = None;
        if let Some((candidate, receiver)) = &self.pending_quarantine {
            match receiver.try_recv() {
                Ok(result) => quarantine_completion = Some((candidate.clone(), result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    quarantine_completion = Some((
                        candidate.clone(),
                        Err("Quarantine operation stopped unexpectedly.".to_owned()),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some((candidate, result)) = quarantine_completion {
            self.pending_quarantine = None;
            let detail = result
                .as_ref()
                .map(String::as_str)
                .unwrap_or_else(|error| error.as_str())
                .to_owned();
            self.record_automation_action("Quarantine Finding", &candidate.virus, &detail);
            if result.is_ok() {
                if let Some(report) = self.scan_report.as_mut() {
                    report
                        .summary
                        .threats
                        .retain(|threat| threat.path != candidate.reported_path);
                    report
                        .quarantine_candidates
                        .retain(|item| item.reported_path != candidate.reported_path);
                    report.summary.infected_files = report.summary.infected_files.saturating_sub(1);
                }
            }
            self.quarantine_notice = Some(result);
        }
        if let Some(receiver) = &self.pending_operation {
            match receiver.try_recv() {
                Ok(result) => {
                    self.operation_notice = Some(result);
                    self.pending_operation = None;
                    self.running_operation = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.operation_notice =
                        Some(Err("MacPorts operation stopped unexpectedly.".to_owned()));
                    self.pending_operation = None;
                    self.running_operation = None;
                    self.running_install_queue = false;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_port_batch {
            match receiver.try_recv() {
                Ok(result) => {
                    self.operation_notice = Some(result);
                    self.pending_port_batch = None;
                    self.running_port_batch = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.operation_notice = Some(Err(
                        "MacPorts batch upgrade stopped unexpectedly.".to_owned(),
                    ));
                    self.pending_port_batch = None;
                    self.running_port_batch = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_port_selfupdate {
            match receiver.try_recv() {
                Ok(result) => {
                    self.operation_notice = Some(result);
                    self.pending_port_selfupdate = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.operation_notice =
                        Some(Err("MacPorts self-update stopped unexpectedly.".to_owned()));
                    self.pending_port_selfupdate = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_port_source {
            match receiver.try_recv() {
                Ok(Ok(source)) => {
                    self.port_source_input = source.current.clone();
                    self.port_source = Some(source);
                    self.port_source_preview = None;
                    self.pending_port_source = None;
                }
                Ok(Err(error)) => {
                    self.port_source_error = Some(error);
                    self.port_source = None;
                    self.pending_port_source = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.port_source_error =
                        Some("MacPorts source loading stopped unexpectedly.".to_owned());
                    self.pending_port_source = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_port_source_apply {
            match receiver.try_recv() {
                Ok(result) => {
                    self.port_source_notice = Some(result);
                    self.pending_port_source_apply = None;
                    self.port_source_preview = None;
                    self.load_port_source();
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.port_source_notice = Some(Err(
                        "MacPorts source change stopped unexpectedly.".to_owned(),
                    ));
                    self.pending_port_source_apply = None;
                    self.port_source_preview = None;
                    self.load_port_source();
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_hosts_preview {
            match receiver.try_recv() {
                Ok(Ok(preview)) => {
                    let summary = language::text_with_values(
                        self.preferences.language,
                        "hosts_preview_summary",
                        &[
                            ("applied", preview.applied.len().to_string()),
                            ("conflicts", preview.conflicts.len().to_string()),
                            ("replaced", preview.replaced.len().to_string()),
                        ],
                    );
                    if let Some(mut task) = self.hosts_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Preview, summary);
                    }
                    self.hosts_preview = Some(preview);
                    self.pending_hosts_preview = None;
                }
                Ok(Err(error)) => {
                    if let Some(mut task) = self.hosts_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.hosts_notice = Some(Err(error));
                    self.pending_hosts_preview = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "hosts_error_preview_stopped",
                    )
                    .to_owned();
                    if let Some(mut task) = self.hosts_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.hosts_notice = Some(Err(error));
                    self.pending_hosts_preview = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        let mut hosts_integrity_completion = None;
        if let Some(receiver) = &self.pending_hosts_integrity {
            match receiver.try_recv() {
                Ok(result) => hosts_integrity_completion = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    hosts_integrity_completion = Some(Err(
                        language::text(
                            self.preferences.language,
                            "hosts_error_integrity_stopped",
                        )
                        .to_owned(),
                    ));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(result) = hosts_integrity_completion {
            self.pending_hosts_integrity = None;
            if let Some(mut task) = self.hosts_integrity_task.take() {
                match &result {
                    Ok(report) => {
                        let status = match report.status {
                            hosts::IntegrityStatus::NotManaged => "hosts_integrity_not_managed",
                            hosts::IntegrityStatus::InvalidMarkers => {
                                "hosts_integrity_invalid_markers"
                            }
                            hosts::IntegrityStatus::MissingFingerprint => {
                                "hosts_integrity_missing_fingerprint"
                            }
                            hosts::IntegrityStatus::Intact => "hosts_integrity_intact",
                            hosts::IntegrityStatus::Changed => "hosts_integrity_changed",
                        };
                        let summary = language::text_with_values(
                            self.preferences.language,
                            "activity_task_hosts_integrity_result",
                            &[
                                ("status", language::text(self.preferences.language, status).to_owned()),
                                ("references", report.saved_references.to_string()),
                            ],
                        );
                        task.finish(app_core::status::OperationStatus::Success, summary);
                    }
                    Err(error) => {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                }
            }
            match result {
                Ok(report) => {
                    let detail = format!(
                        "{} ({} saved fingerprint reference(s)).",
                        report.status.label(),
                        report.saved_references
                    );
                    self.record_automation_action(
                        "Hosts Integrity Check",
                        &report.hosts_path,
                        &detail,
                    );
                    self.hosts_integrity_report = Some(report);
                }
                Err(error) => {
                    self.record_automation_action("Hosts Integrity Check", "System Hosts", &error);
                    self.hosts_integrity_error = Some(error);
                }
            }
        }
        if let Some(receiver) = &self.pending_hosts_apply {
            match receiver.try_recv() {
                Ok(result) => {
                    match &result {
                        Ok(_) => {
                            if let Some(mut task) = self.hosts_apply_task.take() {
                                task.finish(
                                    app_core::status::OperationStatus::Success,
                                    language::text(
                                        self.preferences.language,
                                        "activity_task_hosts_apply_success",
                                    ),
                                );
                            }
                        }
                        Err(error) => {
                            if let Some(mut task) = self.hosts_apply_task.take() {
                                task.finish(
                                    app_core::status::OperationStatus::Failure,
                                    error.clone(),
                                );
                            }
                        }
                    }
                    let applied = result.is_ok();
                    self.pending_hosts_apply = None;
                    if applied {
                        self.hosts_preview = None;
                        self.start_hosts_integrity_check();
                    }
                    self.hosts_notice = Some(result);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "hosts_error_update_stopped",
                    )
                    .to_owned();
                    if let Some(mut task) = self.hosts_apply_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.hosts_notice = Some(Err(error));
                    self.pending_hosts_apply = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_archive_preview {
            match receiver.try_recv() {
                Ok(Ok(preview)) => {
                    let summary = language::text_with_values(
                        self.preferences.language,
                        "activity_task_archive_preview_result",
                        &[("entries", preview.entries.len().to_string())],
                    );
                    if let Some(mut task) = self.archive_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Success, summary);
                    }
                    self.archive_preview = Some(preview);
                    self.pending_archive_preview = None;
                }
                Ok(Err(error)) => {
                    if let Some(mut task) = self.archive_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.archive_notice = Some(Err(error));
                    self.pending_archive_preview = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "activity_task_unexpected_stop",
                    )
                    .to_owned();
                    if let Some(mut task) = self.archive_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.archive_notice = Some(Err(error));
                    self.pending_archive_preview = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_archive_extract {
            match receiver.try_recv() {
                Ok(result) => {
                    let status = match &result {
                        Ok(_) => app_core::status::OperationStatus::Success,
                        Err(_) if self
                            .archive_extract_cancel
                            .as_ref()
                            .is_some_and(|cancel| cancel.is_cancelled()) =>
                        {
                            app_core::status::OperationStatus::Cancelled
                        }
                        Err(_) => app_core::status::OperationStatus::Failure,
                    };
                    let summary = result
                        .as_ref()
                        .map_or_else(|error| error.clone(), Clone::clone);
                    if let Some(mut task) = self.archive_extract_task.take() {
                        task.finish(status, summary);
                    }
                    if result.is_ok() {
                        self.archive_preview = None;
                        self.clear_archive_password();
                        #[cfg(target_os = "macos")]
                        if finder_uninstall::pending_archive_paths_count() > 0 {
                            self.open_finder_archive_when_idle = true;
                        }
                    }
                    self.archive_notice = Some(result);
                    self.pending_archive_extract = None;
                    self.archive_extract_progress = None;
                    self.archive_extract_cancel = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "activity_task_unexpected_stop",
                    )
                    .to_owned();
                    if let Some(mut task) = self.archive_extract_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.archive_notice = Some(Err(error));
                    self.pending_archive_extract = None;
                    self.archive_extract_progress = None;
                    self.archive_extract_cancel = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if let (Some(task), Some(progress)) = (
                        self.archive_extract_task.as_mut(),
                        self.archive_extract_progress.as_ref(),
                    ) {
                        if let Ok(progress) = progress.lock() {
                            let completed = progress
                                .fraction
                                .map(|fraction| (fraction.clamp(0.0, 1.0) * 100.0) as u64);
                            task.progress(
                                language::text(
                                    self.preferences.language,
                                    "activity_task_archive_extract_stage",
                                ),
                                completed,
                                completed.map(|_| 100),
                                String::new(),
                            );
                        }
                    }
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        #[cfg(target_os = "macos")]
        if self.open_finder_archive_when_idle
            && self.pending_archive_preview.is_none()
            && self.pending_archive_extract.is_none()
        {
            self.open_finder_archive_when_idle = false;
            if let Some(path) = finder_uninstall::take_next_archive_path() {
                self.clear_archive_password();
                self.archive_path = path.to_string_lossy().into_owned();
                self.archive_preview = None;
                self.archive_notice = None;
                self.confirm_archive_extract = false;
                self.inspect_archive();
            }
        }
        if let Some(receiver) = &self.pending_compression_preview {
            match receiver.try_recv() {
                Ok(Ok(preview)) => {
                    let summary = language::text_with_values(
                        self.preferences.language,
                        "activity_task_compression_preview_result",
                        &[
                            ("files", preview.file_count.to_string()),
                            ("bytes", preview.total_bytes.to_string()),
                        ],
                    );
                    if let Some(mut task) = self.compression_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Success, summary);
                    }
                    self.compression_preview = Some(preview);
                    self.pending_compression_preview = None;
                }
                Ok(Err(error)) => {
                    if let Some(mut task) = self.compression_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.compression_notice = Some(Err(error));
                    self.pending_compression_preview = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "activity_task_unexpected_stop",
                    )
                    .to_owned();
                    if let Some(mut task) = self.compression_preview_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.compression_notice = Some(Err(error));
                    self.pending_compression_preview = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_compression {
            match receiver.try_recv() {
                Ok(result) => {
                    let status = match &result {
                        Ok(_) => app_core::status::OperationStatus::Success,
                        Err(_) if self
                            .compression_cancel
                            .as_ref()
                            .is_some_and(|cancel| cancel.is_cancelled()) =>
                        {
                            app_core::status::OperationStatus::Cancelled
                        }
                        Err(_) => app_core::status::OperationStatus::Failure,
                    };
                    let summary = result
                        .as_ref()
                        .map_or_else(|error| error.clone(), Clone::clone);
                    if let Some(mut task) = self.compression_task.take() {
                        task.finish(status, summary);
                    }
                    if result.is_ok() {
                        self.compression_preview = None;
                    }
                    self.compression_notice = Some(result);
                    self.pending_compression = None;
                    self.compression_progress = None;
                    self.compression_cancel = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = language::text(
                        self.preferences.language,
                        "activity_task_unexpected_stop",
                    )
                    .to_owned();
                    if let Some(mut task) = self.compression_task.take() {
                        task.finish(app_core::status::OperationStatus::Failure, error.clone());
                    }
                    self.compression_notice = Some(Err(error));
                    self.pending_compression = None;
                    self.compression_progress = None;
                    self.compression_cancel = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if let (Some(task), Some(progress)) = (
                        self.compression_task.as_mut(),
                        self.compression_progress.as_ref(),
                    ) {
                        if let Ok(progress) = progress.lock() {
                            let completed = progress
                                .fraction
                                .map(|fraction| (fraction.clamp(0.0, 1.0) * 100.0) as u64);
                            task.progress(
                                language::text(
                                    self.preferences.language,
                                    "activity_task_compress_stage",
                                ),
                                completed,
                                completed.map(|_| 100),
                                String::new(),
                            );
                        }
                    }
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
    }

    /// Renders the Preferences page. These controls previously lived in the
    /// top bar; the header now only carries the app identity and an entry button.
    fn show_preferences(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let theme = self.theme;
        ui.heading(language::text(language, "preferences_title"));
        ui.label(language::text(language, "preferences_description"));
        ui.add_space(12.0);
        egui::ScrollArea::vertical()
            .id_salt("preferences_page_content")
            .show(ui, |ui| {
                material_card(ui, theme, |ui| {
                    ui.strong(language::text(language, "preferences_appearance"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(language::text(language, "theme"));
                        egui::ComboBox::from_id_salt("preferences_ui_theme")
                            .selected_text(theme_preference_label(language, self.preferences.theme))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.preferences.theme,
                                    theme_choice::ThemeChoice::System,
                                    language::text(language, "theme_system"),
                                );
                                ui.selectable_value(
                                    &mut self.preferences.theme,
                                    theme_choice::ThemeChoice::Light,
                                    language::text(language, "theme_light"),
                                );
                                ui.selectable_value(
                                    &mut self.preferences.theme,
                                    theme_choice::ThemeChoice::Dark,
                                    language::text(language, "theme_dark"),
                                );
                            });
                    });
                });
                ui.add_space(10.0);
                material_card(ui, theme, |ui| {
                    ui.strong(language::text(language, "language"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(language::text(language, "language"));
                        egui::ComboBox::from_id_salt("preferences_ui_language")
                            .selected_text(self.preferences.language.native_label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.preferences.language,
                                    language::Language::System,
                                    language::Language::System.native_label(),
                                );
                                ui.selectable_value(
                                    &mut self.preferences.language,
                                    language::Language::SimplifiedChinese,
                                    "简体中文",
                                );
                                ui.selectable_value(
                                    &mut self.preferences.language,
                                    language::Language::TraditionalChinese,
                                    "繁體中文",
                                );
                                ui.selectable_value(
                                    &mut self.preferences.language,
                                    language::Language::English,
                                    "English",
                                );
                            });
                    });
                });
                ui.add_space(10.0);
                material_card(ui, theme, |ui| {
                    ui.strong(language::text(language, "preferences_notifications"));
                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut self.preferences.download_notifications_enabled,
                        language::text(language, "download_notifications"),
                    )
                    .on_hover_text(language::text(
                        language,
                        "download_notifications_description",
                    ));
                });
                ui.add_space(10.0);
                #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                material_card(ui, theme, |ui| {
                    let (title, enabled, explanation, start_hidden, restore_hint) =
                        if cfg!(target_os = "macos") {
                            (
                                "macos_application_tray_settings",
                                "macos_application_tray_enabled",
                                "macos_application_tray_enabled_description",
                                "macos_application_tray_start_hidden",
                                "macos_application_tray_start_hidden_description",
                            )
                        } else {
                            (
                                "application_tray_settings",
                                "application_tray_enabled",
                                "application_tray_enabled_description",
                                "application_tray_start_hidden",
                                "application_tray_start_hidden_description",
                            )
                        };
                    ui.strong(language::text(language, title));
                    ui.add_space(8.0);
                    let enabled_response = ui.checkbox(
                        &mut self.preferences.application_tray_enabled,
                        language::text(language, enabled),
                    );
                    if cfg!(target_os = "macos") {
                        ui.small(language::text(language, explanation));
                    } else {
                        enabled_response.on_hover_text(language::text(language, explanation));
                    }
                    ui.add_enabled_ui(self.preferences.application_tray_enabled, |ui| {
                        ui.checkbox(
                            &mut self.preferences.application_tray_start_hidden,
                            language::text(language, start_hidden),
                        )
                        .on_hover_text(language::text(language, restore_hint));
                    });
                });
                #[cfg(windows)]
                {
                    ui.add_space(10.0);
                    material_card(ui, theme, |ui| {
                        ui.strong(language::text(language, "rule_manager_settings"));
                        ui.add_space(8.0);
                        egui::ComboBox::from_id_salt("preferences_rule_settings")
                            .selected_text(language::text(language, "rule_manager_settings"))
                            .show_ui(ui, |ui| {
                                ui.checkbox(
                                    &mut self.preferences.ccleaner_auto_save,
                                    language::text(language, "rule_manager_auto_save"),
                                )
                                .on_hover_text(language::text(
                                    language,
                                    "rule_manager_auto_save_description",
                                ));
                            });
                    });
                    ui.add_space(10.0);
                    material_card(ui, theme, |ui| {
                        ui.strong(language::text(language, "ccleaner_data_directory"));
                        ui.add_space(8.0);
                        let current_directory =
                            app_platform_windows::current_ccleaner_data_directory()
                                .map_err(|error| error.to_string());
                        if current_directory.is_err() {
                            if !self.ccleaner_config_directory_read_failed {
                                self.record_session_error(
                                    "Read Cleaner Plus data directory",
                                    "The selected Cleaner Plus data directory could not be read.",
                                    3,
                                );
                                self.ccleaner_config_directory_read_failed = true;
                            }
                        } else {
                            self.ccleaner_config_directory_read_failed = false;
                        }
                        let ccleaner_busy = self.ccleaner_rule_store_panel.is_busy()
                            || self.ccleaner_rule_execution_panel.is_busy()
                            || self.ccleaner_rule_estimate_panel.is_busy()
                            || self
                                .legacy_ccleaner_config_migration_panel
                                .blocks_directory_change();
                        egui::ComboBox::from_id_salt("preferences_ccleaner_data_directory")
                            .selected_text(language::text(language, "ccleaner_data_directory"))
                            .show_ui(ui, |ui| {
                                match current_directory.as_ref() {
                                    Ok(path) => {
                                        ui.label(path.to_string_lossy().into_owned());
                                    }
                                    Err(error) => {
                                        ui.colored_label(app_material::error(), error.as_str());
                                    }
                                }
                                if let Some(error) = self.ccleaner_config_directory_error.as_deref()
                                {
                                    ui.colored_label(app_material::error(), error);
                                }
                                if self.ccleaner_config_directory_changed {
                                    ui.colored_label(
                                        app_material::success(),
                                        language::text(language, "ccleaner_data_directory_changed"),
                                    );
                                }
                                ui.add_enabled_ui(!ccleaner_busy, |ui| {
                                    if ui
                                        .button(language::text(
                                            language,
                                            "ccleaner_data_directory_choose",
                                        ))
                                        .clicked()
                                    {
                                        if let Some(directory) =
                                            rfd::FileDialog::new().pick_folder()
                                        {
                                            self.change_ccleaner_data_directory(Some(&directory));
                                        }
                                    }
                                    if ui
                                        .button(language::text(
                                            language,
                                            "ccleaner_data_directory_reset",
                                        ))
                                        .clicked()
                                    {
                                        self.change_ccleaner_data_directory(None);
                                    }
                                });
                                if ui
                                    .add_enabled(
                                        !ccleaner_busy,
                                        egui::Button::new(language::text(
                                            language,
                                            "legacy_config_migration_open",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.legacy_ccleaner_config_migration_panel.open(language);
                                }
                            });
                    });
                }
            });
        if let Some(error) = self.migration_save_warning.as_deref() {
            ui.colored_label(app_material::warning(), error);
            if ui.button(language::text(language, "preferences_retry_migration")).clicked() {
                let previous_error = self.preferences_error.take();
                let preserve = previous_error != self.migration_save_warning;
                self.persist_ui_preferences();
                if preserve {
                    self.preferences_error = previous_error;
                }
            }
        } else if let Some(error) = self.preferences_error.as_deref() {
            ui.colored_label(
                app_material::warning(),
                language::text(language, "preferences_unavailable"),
            )
            .on_hover_text(error);
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        if let Some(error) = self.application_tray_error.as_deref() {
            ui.colored_label(
                app_material::warning(),
                language::text(language, "preferences_unavailable"),
            )
            .on_hover_text(error);
        }
    }
}

impl eframe::App for UnifiedApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.theme = theme_mode(context.theme());
        if self.preferences.language.effective() == language::Language::English
            && !self.cleaner_language_pack_started
        {
            let cache_directory = user_preferences::preferences_path()
                .ok()
                .and_then(|path| path.parent().map(|parent| parent.join("i18n")));
            self.pending_cleaner_language_pack =
                Some(cleaner_language_pack::load_in_background(cache_directory));
            self.cleaner_language_pack_started = true;
        }
        if let Some(receiver) = self.pending_cleaner_language_pack.as_ref() {
            let mut received_pack = false;
            let mut disconnected = false;
            loop {
                match receiver.try_recv() {
                    Ok(cleaner_language_pack::TranslationPackEvent::Loaded(pack, source)) => {
                        self.activity_task_handle.record_session_diagnostic(
                            activity_task_handle::SessionDiagnosticLevel::Info,
                            "English language pack",
                            format!("Loaded version {} from {source:?}", pack.version),
                        );
                        language::install_english_overrides(pack.translations);
                        received_pack = true;
                    }
                    Ok(cleaner_language_pack::TranslationPackEvent::RefreshUnavailable) => {
                        self.activity_task_handle.record_sampled_session_warning(
                            "Refresh English language pack",
                            "The upstream language pack could not be refreshed; the built-in English dictionary remains active.",
                            1,
                        );
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if received_pack {
                context.request_repaint();
            }
            if disconnected {
                self.pending_cleaner_language_pack = None;
            }
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        self.update_application_tray(context);
        #[cfg(target_os = "macos")]
        if macos_window::take_reopen_request()
            && (self.application_tray_window_hidden
                || context.input(|input| input.viewport().minimized == Some(true)))
        {
            self.restore_application_window(context);
        }
        if let Some(error) = self
            .osxutility_update_panel
            .poll(context, &mut self.preferences)
        {
            self.activity_task_handle.record_sampled_session_error(
                "Application update",
                error.as_str(),
                3,
            );
            self.preferences_error = Some(error);
        }
        let onboarding_autostart_result = self
            .pending_onboarding_autostart
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match onboarding_autostart_result {
            Some(Ok(Ok(()))) => self.pending_onboarding_autostart = None,
            Some(Ok(Err(error))) => {
                self.activity_task_handle.record_sampled_session_error(
                    "First-run sign-in launch",
                    error.as_str(),
                    1,
                );
                self.pending_onboarding_autostart = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.activity_task_handle.record_sampled_session_error(
                    "First-run sign-in launch",
                    "The sign-in launch operation stopped unexpectedly.",
                    1,
                );
                self.pending_onboarding_autostart = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
        #[cfg(windows)]
        {
            let migration_result = self
                .pending_legacy_kudu_autostart
                .as_ref()
                .map(|receiver| receiver.try_recv());
            match migration_result {
                Some(Ok(Ok(()))) => {
                    self.pending_legacy_kudu_autostart = None;
                    self.preferences.pending_legacy_kudu_autostart = None;
                    self.persist_ui_preferences();
                    if let Some(error) = &self.preferences_error {
                        self.migration_save_warning = Some(error.clone());
                        self.activity_task_handle.record_sampled_session_error(
                            "Save migrated Kudu sign-in launch",
                            error.as_str(),
                            1,
                        );
                    }
                }
                Some(Ok(Err(error))) => {
                    self.activity_task_handle.record_sampled_session_error(
                        "Migrate Kudu sign-in launch",
                        error.as_str(),
                        1,
                    );
                    self.pending_legacy_kudu_autostart = None;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.activity_task_handle.record_sampled_session_error(
                        "Migrate Kudu sign-in launch",
                        "The legacy sign-in launch migration stopped unexpectedly.",
                        1,
                    );
                    self.pending_legacy_kudu_autostart = None;
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
                None => {}
            }
        }
        if self.page != Page::Agent {
            self.agent_catalog_panel.cancel_auto_send_when_hidden();
            self.agent_catalog_panel.clear_secret(context);
        }
        #[cfg(target_os = "macos")]
        self.update_archive_default_handler(context);
        if self.page != Page::AndroidDevices {
            self.android_device_panel.clear_if_inactive();
        }
        #[cfg(windows)]
        if self.page != Page::Cleanup {
            self.ccleaner_rule_estimate_tab_active = false;
            self.ccleaner_rule_store_tab_active = false;
            self.ccleaner_space_usage_tab_active = false;
            self.ccleaner_space_usage_panel.clear_entry_scan_pending();
            self.ccleaner_download_organizer_tab_active = false;
            self.ccleaner_download_organizer_panel
                .clear_entry_scan_pending();
            self.ccleaner_softlink_tab_active = false;
            self.ccleaner_softlink_panel.clear_entry_analysis_pending();
            self.kudu_leftovers_tab_active = false;
        }
        #[cfg(target_os = "macos")]
        {
            let finder_application_paths = finder_uninstall::take_application_paths();
            if !finder_application_paths.is_empty() {
                self.restore_application_window(context);
                self.macos_navigation.reveal(Page::Applications);
                self.page = Page::Applications;
                self.show_uninstall_history = false;
                self.show_mac_app_uninstall = true;
                self.mac_app_uninstall_panel
                    .focus_requested_applications(finder_application_paths);
            }
            if finder_uninstall::take_archive_open_request() {
                self.restore_application_window(context);
                self.macos_navigation.reveal(Page::Archives);
                self.open_finder_archive_when_idle = true;
                self.page = Page::Archives;
                self.archive_tab = archives_ui::ArchiveTab::Extract;
            }
            self.poll_sparkle_recovery(context);
            self.poll_sparkle_install(context);
        }
        if (self.monitor_auto_refresh || self.preferences.desktop_overlay_enabled)
            && self.pending_monitoring.is_none()
            && self
                .monitor_last_refresh
                .is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(5))
        {
            self.refresh_monitoring();
        }
        context.request_repaint_after(std::time::Duration::from_millis(500));
        self.poll_tasks(context);
        #[cfg(unix)]
        {
            self.posix_kudu_malware_panel.poll(context);
            for (action, target, detail) in self.posix_kudu_malware_panel.take_history_events() {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        #[cfg(windows)]
        {
            self.full_disk_large_files_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in self
                .full_disk_large_files_panel
                .take_history_events()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.windows_clear_panel
                .poll(context, self.preferences.language);
        }
        #[cfg(any(windows, unix))]
        {
            self.kudu_schedules_panel
                .poll(context, self.preferences.language);
            let schedule_host_busy = self.schedule_host_busy();
            let was_busy = self.kudu_schedule_host_busy.swap(
                schedule_host_busy,
                std::sync::atomic::Ordering::AcqRel,
            );
            if was_busy && !schedule_host_busy {
                self.kudu_schedule_host_generation
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            }
            #[cfg(windows)]
            self.kudu_schedule_runner.poll(context, schedule_host_busy);
            #[cfg(unix)]
            self.posix_kudu_schedule_runner
                .poll(context, schedule_host_busy);
            #[cfg(windows)]
            self.kudu_schedules_panel
                .append_runner_messages(self.kudu_schedule_runner.take_log_messages());
            #[cfg(unix)]
            self.kudu_schedules_panel.append_runner_messages(
                self.posix_kudu_schedule_runner.take_log_messages(),
            );
        }
        #[cfg(target_os = "macos")]
        self.update_menu_bar_tray(context);
        #[cfg(unix)]
        {
            let storage_history_other_operations_busy =
                self.cleanup_busy_excluding_storage_history()
                    || self.security_operation_running();
            self.kudu_storage_history_panel.poll(
                context,
                storage_history_other_operations_busy,
                self.preferences.language,
            );
            for event in self.kudu_storage_history_panel.take_history_events() {
                self.record_automation_action(&event.action, &event.target, &event.detail);
            }
        }
        #[cfg(windows)]
        {
            self.kudu_disk_maintenance_panel.poll(context);
            self.kudu_disk_repair_panel
                .poll(context, self.preferences.language);
            self.compute_sharing_panel
                .poll(context, self.preferences.language);
            self.user_data_migration_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in self
                .user_data_migration_panel
                .take_history_events(self.preferences.language)
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.software_move_panel
                .poll(context, self.preferences.language);
            for (action, target, detail) in self
                .software_move_panel
                .take_history_events(self.preferences.language)
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let storage_history_other_operations_busy =
                self.cleanup_busy_excluding_storage_history() || self.security_operation_running();
            self.kudu_storage_history_panel
                .poll(
                    context,
                    storage_history_other_operations_busy,
                    self.preferences.language,
                );
            for event in self.kudu_storage_history_panel.take_history_events() {
                self.record_automation_action(&event.action, &event.target, &event.detail);
            }
            self.kudu_file_shredder_panel
                .poll(context, self.preferences.language);
            for event in self.kudu_file_shredder_panel.take_history_events() {
                self.record_automation_action(&event.action, &event.target, &event.detail);
            }
            self.kudu_downloads_review_panel.poll(context);
            for event in self
                .kudu_downloads_review_panel
                .take_history_events(self.preferences.language)
            {
                self.record_automation_action(&event.action, &event.target, &event.detail);
            }
            let disk_analyzer_other_operations_busy =
                self.cleanup_busy_excluding_disk_analyzer() || self.security_operation_running();
            self.kudu_disk_analyzer_panel
                .poll(context, disk_analyzer_other_operations_busy);
            self.kudu_registry_cleaner_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.kudu_registry_cleaner_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.kudu_network_cleanup_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.kudu_network_cleanup_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.kudu_invalid_shortcuts_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.kudu_invalid_shortcuts_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let service_manager_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_service_manager_panel
                .poll(
                    context,
                    service_manager_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_service_manager_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let recovery_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_recovery_panel
                .poll(
                    context,
                    recovery_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_recovery_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let driver_manager_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_driver_manager_panel
                .poll(
                    context,
                    driver_manager_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_driver_manager_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let debloater_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_debloater_panel
                .poll(
                    context,
                    debloater_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_debloater_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.win11_debloat_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.win11_debloat_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.win11_upgrade_compatibility_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.win11_upgrade_compatibility_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.windows_activation_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.windows_activation_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let context_menu_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_context_menu_panel
                .poll(
                    context,
                    context_menu_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_context_menu_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let game_mode_other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_game_mode_panel
                .poll(
                    context,
                    game_mode_other_operations_busy,
                    self.preferences.language,
                );
            while let Some((action, target, detail)) =
                self.kudu_game_mode_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            let mut firewall_history_events = Vec::new();
            let language = self.preferences.language;
            if let Some(panel) = self.windows_firewall_audit_panel.as_mut() {
                panel.poll(context, language);
                while let Some(event) = panel.take_history_event() {
                    firewall_history_events.push(event);
                }
            }
            if let Some(panel) = self.windows_cve_scanner_panel.as_mut() {
                panel.poll(context, language);
            }
            if let Some(panel) = self.windows_app_privacy_panel.as_mut() {
                panel.poll(context, language);
            }
            let mut privacy_history_events = Vec::new();
            if let Some(panel) = self.windows_privacy_settings_panel.as_mut() {
                panel.poll(context, language);
                while let Some(event) = panel.take_history_event() {
                    privacy_history_events.push(event);
                }
            }
            self.windows_kudu_cloud_panel
                .poll_background(context, language);
            self.windows_kudu_threat_monitor_panel
                .poll_notifications(context, self.theme, language);
            let cloud_status = self.windows_kudu_cloud_agent.status();
            self.windows_kudu_breach_monitor_panel
                .sync_cloud_status(&cloud_status);
            self.windows_kudu_breach_monitor_panel
                .poll(context, language);
            let mut malware_history_events = Vec::new();
            if let Some(panel) = self.kudu_malware_quarantine_panel.as_mut() {
                panel.poll(context);
                malware_history_events = panel.take_history_events();
            }
            for (action, target, detail) in malware_history_events {
                self.record_automation_action(&action, &target, &detail);
            }
            let mut cloud_history_events = Vec::new();
            while let Some(event) = self.windows_kudu_cloud_panel.take_history_event() {
                cloud_history_events.push(event);
            }
            for (action, target, detail) in firewall_history_events {
                self.record_automation_action(&action, &target, &detail);
            }
            for (action, target, detail) in privacy_history_events {
                self.record_automation_action(&action, &target, &detail);
            }
            for (action, target, detail) in cloud_history_events {
                self.record_automation_action(&action, &target, &detail);
            }
            self.stale_uninstall_panel
                .poll(context, self.preferences.language);
            self.windows_uninstaller_panel.poll(self.preferences.language);
            if let Some((action, target, detail)) =
                self.windows_uninstaller_panel.take_completion_history()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.scheduled_cleanup_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.scheduled_cleanup_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        self.application_collections_panel.poll(context);
        while let Some((action, target, detail)) =
            self.application_collections_panel.take_history_event()
        {
            self.record_automation_action(&action, &target, &detail);
        }
        #[cfg(target_os = "macos")]
        {
            self.mac_app_uninstall_panel.poll(context);
            while let Some((action, target, detail)) =
                self.mac_app_uninstall_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
            self.uninstall_history_panel
                .poll(context, self.preferences.language);
            while let Some((action, target, detail)) =
                self.uninstall_history_panel.take_history_event()
            {
                self.record_automation_action(&action, &target, &detail);
            }
        }
        self.maybe_start_scheduled_security_scan();
        self.maybe_start_scheduled_beaglex_scan();
        let colors = palette(self.theme);
        let previous_preferences = self.preferences.clone();
        #[cfg(windows)]
        self.legacy_ccleaner_config_migration_panel
            .show(context, self.preferences.language);
        #[cfg(windows)]
        if self
            .legacy_ccleaner_config_migration_panel
            .take_acknowledgement_request()
        {
            self.preferences.ccleaner_legacy_migration_acknowledged = true;
        }
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        if !self.preferences.application_tray_enabled {
            self.preferences.application_tray_start_hidden = false;
        }
        #[cfg(target_os = "macos")]
        if let Some(page) = self.macos_navigation.show(
            context,
            self.page,
            self.theme,
            self.preferences.language,
            self.preferences_error
                .as_deref()
                .or(self.application_tray_error.as_deref()),
        ) {
            if page != self.page {
                self.page = page;
                if page == Page::PosixKuduSettings {
                    self.kudu_settings_panel
                        .refresh_on_entry(self.preferences.language);
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        egui::SidePanel::left("navigation")
            .exact_width(205.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.surface_container)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(context, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.0);
                    let language = self.preferences.language;
                    ui.label(
                        RichText::new(language::text(language, "workspace"))
                            .small()
                            .strong()
                            .color(colors.text_secondary),
                    );
                    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                    let tray_error = self.application_tray_error.as_deref();
                    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
                    let tray_error: Option<&str> = None;
                    if let Some(error) = self.preferences_error.as_deref().or(tray_error) {
                        ui.label(
                            RichText::new(language::text(language, "preferences_unavailable"))
                                .small()
                                .color(app_material::warning()),
                        )
                        .on_hover_text(error);
                    }
                    ui.add_space(10.0);
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Overview,
                        "Overview",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Activity,
                        "Activity",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Agent,
                        "AI agent",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::AndroidHelp,
                        "Android help",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::AndroidDevices,
                        "Android devices",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Applications,
                        "Applications",
                        colors.primary,
                    );
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsUninstaller,
                        "Software uninstaller",
                        colors.primary,
                    ) {
                        let external_busy = self.security_operation_running();
                        self.windows_uninstaller_panel.refresh_on_entry(
                            external_busy,
                            self.preferences.language,
                        );
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsContextMenu,
                        "Context menu",
                        colors.primary,
                    ) {
                        self.kudu_context_menu_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsKuduSettings,
                        language::text(self.preferences.language, "kudu_settings_nav"),
                        colors.primary,
                    ) {
                        self.kudu_settings_panel
                            .refresh_on_entry(self.preferences.language);
                    }
                    #[cfg(unix)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::PosixKuduSettings,
                        language::text(self.preferences.language, "kudu_settings_nav"),
                        colors.primary,
                    ) {
                        self.kudu_settings_panel
                            .refresh_on_entry(self.preferences.language);
                    }
                    #[cfg(windows)]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsAssociationRestore,
                        language::text(self.preferences.language, "association_restore_nav"),
                        colors.primary,
                    );
                    #[cfg(windows)]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::KuduAbout,
                        language::text(self.preferences.language, "kudu_about_nav"),
                        colors.primary,
                    );
                    #[cfg(windows)]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsActivation,
                        "Windows activation",
                        colors.primary,
                    );
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsServiceManager,
                        "Service manager",
                        colors.primary,
                    ) {
                        self.kudu_service_manager_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsRecovery,
                        "Recovery center",
                        colors.primary,
                    ) {
                        self.kudu_recovery_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsDriverManager,
                        "Driver manager",
                        colors.primary,
                    ) {
                        self.kudu_driver_manager_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsDebloater,
                        "App debloater",
                        colors.primary,
                    ) {
                        self.kudu_debloater_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsWin11Debloat,
                        "Win11 Debloat",
                        colors.primary,
                    ) {
                        self.win11_debloat_panel.refresh_on_entry();
                    }
                    #[cfg(windows)]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::WindowsWin11UpgradeCompatibility,
                        "Win11 upgrade compatibility",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Packages,
                        "Packages",
                        colors.primary,
                    );
                    #[cfg(windows)]
                    let security_label = {
                        let flagged_count = self
                            .windows_kudu_threat_monitor_panel
                            .flagged_count()
                            .saturating_add(
                                self.windows_kudu_breach_monitor_panel.unacknowledged_count(),
                            );
                        if flagged_count > 0 {
                            format!("Security ({flagged_count})")
                        } else {
                            "Security".to_owned()
                        }
                    };
                    #[cfg(not(windows))]
                    let security_label = "Security".to_owned();
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Security,
                        &security_label,
                        colors.primary,
                    ) {
                        #[cfg(windows)]
                        {
                            let mut external_busy = self.security_operation_running();
                            if let Some(panel) = self.windows_firewall_audit_panel.as_mut() {
                                panel.refresh_on_entry(external_busy);
                            }
                            external_busy = self.security_operation_running();
                            if let Some(panel) = self.windows_privacy_settings_panel.as_mut() {
                                panel.refresh_on_entry(external_busy);
                            }
                        }
                    }
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Cleanup,
                        "Cleanup",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Monitoring,
                        "Monitoring",
                        colors.primary,
                    );
                    #[cfg(any(windows, unix))]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::KuduPerformanceDiagnostics,
                        language::text(self.preferences.language, "kudu_diag_nav"),
                        colors.primary,
                    );
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::ComputeSharing,
                        "Compute sharing",
                        colors.primary,
                    ) {
                        self.compute_sharing_panel.on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::UserDataMigration,
                        "User data migration",
                        colors.primary,
                    ) {
                        self.user_data_migration_panel.on_entry();
                    }
                    #[cfg(windows)]
                    if navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::SoftwareMove,
                        "Software migration",
                        colors.primary,
                    ) {
                        self.software_move_panel.on_entry();
                    }
                    #[cfg(windows)]
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::ProcessManagement,
                        "Process management",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Automation,
                        "Automation",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Startup,
                        "Startup items",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Hosts,
                        "Hosts",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Archives,
                        "Archives",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Downloads,
                        "Downloads",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Screenshots,
                        "Screenshots",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::Preferences,
                        "Preferences",
                        colors.primary,
                    );
                    navigation_item(
                        ui,
                        &mut self.page,
                        self.preferences.language,
                        Page::About,
                        "About",
                        colors.primary,
                    );
                });
            });
        if self.page != Page::Monitoring {
            self.confirm_process_termination = None;
        }
        #[cfg(windows)]
        if self.page != Page::ProcessManagement {
            self.process_management_panel.cancel_pending_confirmation();
        }
        let agent_language = self.preferences.language;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(context, |ui| match self.page {
                Page::Overview => self.show_overview(ui),
                Page::Preferences => self.show_preferences(ui),
                Page::About => {
                    about_panel::show(ui, self.theme, self.preferences.language);
                    if let Some(error) = self.osxutility_update_panel.show(
                        ui,
                        self.theme,
                        &mut self.preferences,
                    ) {
                        self.preferences_error = Some(error);
                        if let Some(error) = self.preferences_error.as_deref() {
                            self.record_preferences_save_error(error);
                        }
                    }
                }
                Page::Activity => self.show_activity(ui),
                Page::Agent => {
                    self.agent_catalog_panel.show(
                        ui,
                        self.theme,
                        agent_language,
                        &mut self.preferences,
                    );
                    for (context, error) in self.agent_catalog_panel.take_session_errors() {
                        self.record_session_error(context, &error, 3);
                    }
                }
                Page::AndroidHelp => self.show_android_help(ui),
                Page::AndroidDevices => self.android_device_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                ),
                Page::Applications => self.show_applications(ui),
                Page::Packages => self.show_packages(ui),
                Page::Security => {
                    egui::ScrollArea::vertical()
                        .id_salt("security_page_content")
                        .show(ui, |ui| {
                            self.show_security(ui);
                            #[cfg(any(target_os = "linux", target_os = "macos"))]
                            {
                                let language = self.preferences.language;
                                let panel_busy = self.posix_kudu_malware_panel.is_busy();
                                let host_busy = self.security_operation_running() && !panel_busy;
                                material_card(ui, self.theme, |ui| {
                                    ui.heading(crate::language::text(
                                        language,
                                        "kudu_malware_panel_title",
                                    ));
                                    self.posix_kudu_malware_panel
                                        .show(ui, host_busy, language);
                                });
                            }
                            #[cfg(windows)]
                            {
                                let language = self.preferences.language;
                                let panel_busy = self
                                    .kudu_malware_quarantine_panel
                                    .as_ref()
                                    .is_some_and(
                                        kudu_malware_quarantine_panel::KuduMalwareQuarantinePanel::is_busy,
                                    );
                                let host_busy = self.security_operation_running() && !panel_busy;
                                if let Some(panel) =
                                    self.kudu_malware_quarantine_panel.as_mut()
                                {
                                    material_card(ui, self.theme, |ui| {
                                        ui.heading(crate::language::text(
                                            language,
                                            "kudu_malware_panel_title",
                                        ));
                                        panel.show(ui, host_busy, language);
                                    });
                                } else if let Some(error) =
                                    self.kudu_malware_quarantine_error.as_deref()
                                {
                                    material_card(ui, self.theme, |ui| {
                                        ui.heading(crate::language::text(
                                            language,
                                            "kudu_malware_panel_title",
                                        ));
                                        ui.colored_label(app_material::error(), error);
                                    });
                                }
                            }
                        });
                }
                Page::Cleanup => self.show_cleanup(ui),
                Page::Monitoring => self.show_monitoring(ui),
                #[cfg(any(windows, unix))]
                Page::KuduPerformanceDiagnostics => {
                    if let Some(panel) = self.kudu_performance_diagnostics_panel.as_mut() {
                        panel.show(ui, context, self.theme, self.preferences.language);
                    } else {
                        material_card(ui, self.theme, |ui| {
                            ui.heading(language::text(
                                self.preferences.language,
                                "kudu_diag_title",
                            ));
                            ui.colored_label(
                                app_material::error(),
                                self.kudu_performance_diagnostics_error
                                    .as_deref()
                                    .unwrap_or("Kudu diagnostics are unavailable."),
                            );
                        });
                    }
                }
                #[cfg(windows)]
                Page::ComputeSharing => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.compute_sharing_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::UserDataMigration => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.user_data_migration_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::SoftwareMove => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.software_move_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::ProcessManagement => {
                    let theme = self.theme;
                    let language = self.preferences.language;
                    let elevated = app_platform_windows::windows_is_elevated();
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running_excluding_process_management();
                    let panel = &mut self.process_management_panel;
                    material_card(ui, theme, |ui| {
                        panel.show(ui, theme, language, other_operations_busy, elevated)
                    });
                }
                Page::Automation => {
                    self.show_automation(ui);
                    #[cfg(any(windows, unix))]
                    {
                        ui.add_space(18.0);
                        let other_busy = self.schedule_host_busy()
                            || self.kudu_schedule_execution_busy();
                        self.kudu_schedules_panel.show(
                            ui,
                            self.theme,
                            self.preferences.language,
                            other_busy,
                        );
                    }
                }
                Page::Startup => self.show_startup(ui),
                Page::Hosts => self.show_hosts(ui),
                Page::Archives => self.show_archives(ui),
                Page::Downloads => self.show_downloads(ui),
                Page::Screenshots => self.show_screenshots(ui),
                #[cfg(windows)]
                Page::WindowsUninstaller => self.show_windows_uninstaller_page(ui),
                #[cfg(windows)]
                Page::WindowsContextMenu => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_context_menu_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsKuduSettings => {
                    let language = self.preferences.language;
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    material_card(ui, self.theme, |ui| {
                        self.kudu_settings_panel
                            .show(ui, language, other_operations_busy)
                    });
                }
                #[cfg(unix)]
                Page::PosixKuduSettings => {
                    let language = self.preferences.language;
                    let other_operations_busy =
                        self.cleanup_busy() || self.security_operation_running();
                    material_card(ui, self.theme, |ui| {
                        self.kudu_settings_panel
                            .show(ui, language, other_operations_busy)
                    });
                }
                #[cfg(windows)]
                Page::WindowsAssociationRestore => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.windows_association_restore_panel.show(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                        app_platform_windows::CCLEANER_ASSOCIATIONS_CONFIRMATION,
                        |phrase| {
                            app_platform_windows::restore_default_explorer_associations(&phrase)
                                .map_err(|error| error.to_string())
                        },
                    );
                }
                #[cfg(windows)]
                Page::KuduAbout => {
                    kudu_about_panel::show(ui, self.theme, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsActivation => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.windows_activation_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsServiceManager => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_service_manager_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsRecovery => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_recovery_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsDriverManager => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_driver_manager_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsDebloater => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_debloater_panel
                        .show(ui, self.theme, other_operations_busy, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsWin11Debloat => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy_excluding_win11_debloat();
                    self.win11_debloat_panel
                        .show(ui, self.theme, other_operations_busy, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsWin11UpgradeCompatibility => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy_excluding_win11_debloat();
                    material_card(ui, self.theme, |ui| {
                        self.win11_upgrade_compatibility_panel.show(
                            ui,
                            other_operations_busy,
                            self.preferences.language,
                        )
                    });
                }
            });
        if self.preferences != previous_preferences {
            if self.preferences.theme != previous_preferences.theme {
                app_material::apply_theme_preference(context, self.preferences.theme.into());
                self.theme = theme_mode(context.theme());
            }
            #[cfg(windows)]
            let rule_save_error =
                if self.preferences.ccleaner_auto_save != previous_preferences.ccleaner_auto_save {
                    self.ccleaner_rule_manager_panel
                        .set_auto_save_enabled(self.preferences.ccleaner_auto_save)
                        .err()
                } else {
                    None
                };
            self.persist_ui_preferences();
            #[cfg(windows)]
            if self.preferences_error.is_none() {
                self.preferences_error = rule_save_error;
            }
        }
        self.show_port_confirmation(context);
        self.show_mas_confirmation(context);
        self.show_port_install_queue_confirmation(context);
        self.show_port_batch_confirmation(context);
        self.show_port_selfupdate_confirmation(context);
        self.show_port_source_confirmation(context);
        self.show_brew_confirmation(context);
        self.show_brew_batch_confirmation(context);
        self.show_brew_uninstall_confirmation(context);
        self.show_brew_update_confirmation(context);
        self.show_windows_scan_confirmation(context);
        self.show_windows_update_confirmation(context);
        self.show_windows_package_action_confirmation(context);
        self.show_linux_confirmation(context);
        self.show_hosts_confirmation(context);
        self.show_archive_confirmation(context);
        self.show_download_confirmation(context);
        self.show_process_confirmation(context);
        self.show_startup_confirmation(context);
        self.show_ccleaner_autostart_confirmation(context);
        self.show_linux_startup_confirmation(context);
        self.show_mac_startup_confirmation(context);
        self.show_empty_folder_confirmation(context);
        self.show_orphan_trash_confirmation(context);
        self.show_large_file_confirmation(context);
        self.show_duplicate_confirmation(context);
        #[cfg(windows)]
        self.kudu_history_share_panel
            .show(context, self.preferences.language);
        self.show_compression_confirmation(context);
        self.show_screenshot_pinned_viewport(context);
        self.show_automation_confirmation(context);
        self.show_quarantine_confirmation(context);
        if desktop_overlay::show(
            context,
            self.monitor_snapshot.as_ref(),
            self.preferences.desktop_overlay_enabled,
        ) {
            self.preferences.desktop_overlay_enabled = false;
            self.persist_ui_preferences();
        }
        #[cfg(target_os = "macos")]
        if !self.preferences.desktop_overlay_enabled {
            self.desktop_overlay_configured_macos = false;
        } else if !self.desktop_overlay_configured_macos {
            self.desktop_overlay_configured_macos = desktop_overlay_macos::configure();
        }

        if !self.preferences.first_run_onboarding_completed {
            #[cfg(windows)]
            let scheduled_clean_supported = true;
            #[cfg(not(windows))]
            let scheduled_clean_supported = false;
            let selected_language = self.first_run_onboarding.selected_language();
            let options = self.first_run_onboarding.show(
                context,
                self.preferences.language,
                self.theme,
                scheduled_clean_supported,
            );
            if let Some(language) = selected_language {
                if self.preferences.language != language {
                    self.preferences.language = language;
                    self.persist_ui_preferences();
                }
            }
            if let Some(options) = options {
                self.preferences.language = options.language;
                self.preferences.application_tray_enabled = options.tray_enabled;
                if !options.tray_enabled {
                    self.preferences.application_tray_start_hidden = false;
                }
                self.preferences.first_run_onboarding_completed = true;
                self.persist_ui_preferences();
                #[cfg(windows)]
                {
                    if options.scheduled_clean {
                        if let Err(error) = self
                            .kudu_schedules_panel
                            .enable_onboarding_weekly_schedule(options.language)
                        {
                            self.activity_task_handle.record_sampled_session_error(
                                "First-run weekly cleanup schedule",
                                error.as_str(),
                                1,
                            );
                        }
                    }
                    if let Err(error) = persist_kudu_onboarding_state(options) {
                        self.activity_task_handle.record_sampled_session_error(
                            "Migrate Kudu onboarding preferences",
                            error.as_str(),
                            1,
                        );
                    }
                }
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(startup::set_application_autostart(options.run_at_startup));
                });
                self.pending_onboarding_autostart = Some(receiver);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.activity_task_handle.cancel_all_active();
        if !self
            .activity_task_handle
            .wait_for_shutdown_workers(std::time::Duration::from_secs(8))
        {
            eprintln!("A Cleaner Plus Toolbox worker did not finish cleanly during shutdown; partial progress may require review.");
        }
        self.persist_automation();
        #[cfg(windows)]
        {
            if self.preferences.ccleaner_auto_save {
                if let Err(error) = self.ccleaner_rule_manager_panel.save_pending_changes() {
                    eprintln!("Could not save Cleaner Plus rules on exit: {error}");
                }
            }
            self.kudu_schedule_runner.cancel_active();
            let _ = self.kudu_schedule_runtime.stop();
        }
        #[cfg(unix)]
        {
            self.posix_kudu_schedule_runner.cancel_active();
            if let Err(error) = self.posix_kudu_schedule_runtime.stop() {
                eprintln!("Could not stop the POSIX Kudu schedule runtime cleanly: {error}");
            }
            if !self
                .posix_kudu_schedule_runner
                .wait_for_shutdown(std::time::Duration::from_secs(8))
            {
                eprintln!("A POSIX Kudu scheduled scan did not finish during shutdown.");
            }
        }
    }
}

#[cfg(windows)]
fn persist_kudu_onboarding_state(options: onboarding::OnboardingOptions) -> Result<(), String> {
    use app_core::kudu_config::KuduSettingsProvider;

    let store = app_platform_windows::WindowsKuduSettingsStore;
    let mut config = store.read_config()?.unwrap_or_else(|| {
        serde_json::json!({
            "machineId": "",
            "onboardingComplete": false,
            "windowState": null,
            "settings": {}
        })
    });
    let root = config
        .as_object_mut()
        .ok_or("Kudu config root must be a JSON object.")?;
    root.insert(
        "onboardingComplete".to_owned(),
        serde_json::Value::Bool(true),
    );
    let settings = root
        .entry("settings".to_owned())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Kudu settings must be a JSON object.")?;
    let language = match options.language {
        language::Language::SimplifiedChinese => "zh-Hans",
        language::Language::TraditionalChinese => "zh-Hant",
        language::Language::System => "system",
        language::Language::English => "en",
        _ => "en",
    };
    settings.insert(
        "language".to_owned(),
        serde_json::Value::String(language.to_owned()),
    );
    settings.insert(
        "minimizeToTray".to_owned(),
        serde_json::Value::Bool(options.tray_enabled),
    );
    settings.insert(
        "runAtStartup".to_owned(),
        serde_json::Value::Bool(options.run_at_startup),
    );
    store.write_config(&config)
}

#[cfg(windows)]
fn windows_software_update_history_entry(
    receipt: app_core::kudu_software_updater::SoftwareUpdateBatchReceipt,
    language: language::Language,
) -> app_core::kudu_history::ScanHistoryEntry {
    let total = receipt.apps.len().min(u64::MAX as usize) as u64;
    let succeeded = (receipt.result.succeeded as u64).min(total);
    let failed = (receipt.result.failed as u64).min(total.saturating_sub(succeeded));
    app_core::kudu_history::ScanHistoryEntry {
        id: app_core::operation_id::OperationId::new().to_string(),
        entry_type: app_core::kudu_history::HistoryEntryType::SoftwareUpdate,
        timestamp: windows_kudu_utc_timestamp_now(),
        duration: receipt.elapsed_milliseconds.min(u64::MAX as u128) as u64,
        total_items_found: total,
        total_items_cleaned: succeeded,
        total_items_skipped: total.saturating_sub(succeeded.saturating_add(failed)),
        total_space_saved: 0,
        categories: vec![app_core::kudu_history::HistoryCategory {
            name: crate::language::text(language, "software_updater_title").to_owned(),
            category_type: Some("software-update".to_owned()),
            items_found: total,
            items_cleaned: succeeded,
            space_saved: 0,
        }],
        error_count: failed,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

#[cfg(windows)]
fn windows_kudu_utc_timestamp_now() -> String {
    let time = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}

#[cfg(not(target_os = "macos"))]
fn navigation_item(
    ui: &mut egui::Ui,
    selected: &mut Page,
    language: language::Language,
    page: Page,
    label: &str,
    primary: Color32,
) -> bool {
    let active = *selected == page;
    let label = language::navigation_label(language, label);
    let text = if active {
        RichText::new(label).strong().color(primary)
    } else {
        RichText::new(label)
    };
    let clicked = ui
        .scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.add_sized(
                    [ui.available_width(), 40.0],
                    egui::Button::selectable(active, text),
                )
            },
        )
        .inner
        .clicked();
    if clicked {
        let changed = *selected != page;
        *selected = page;
        return changed;
    }
    false
}

fn theme_mode(theme: egui::Theme) -> ThemeMode {
    match theme {
        egui::Theme::Light => ThemeMode::Light,
        egui::Theme::Dark => ThemeMode::Dark,
    }
}

fn theme_preference_label(
    language: language::Language,
    preference: theme_choice::ThemeChoice,
) -> &'static str {
    let key = match preference {
        theme_choice::ThemeChoice::System => "theme_system",
        theme_choice::ThemeChoice::Light => "theme_light",
        theme_choice::ThemeChoice::Dark => "theme_dark",
    };
    language::text(language, key)
}

fn material_card(ui: &mut egui::Ui, mode: ThemeMode, content: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(mode);
    let content_width = (ui.available_width() - 32.0).max(0.0);
    egui::Frame::new()
        .fill(colors.surface_container)
        .corner_radius(egui::CornerRadius::same(18))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(content_width);
            content(ui);
        });
}

fn loading(ui: &mut egui::Ui, message: &str) {
    ui.add_space(24.0);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(message);
    });
}

fn main() {
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--internal-rpi-resource-manager"))
    {
        let arguments = std::env::args_os().skip(2).collect::<Vec<_>>();
        let arguments = match arguments
            .into_iter()
            .map(|argument| argument.into_string())
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(arguments) => arguments,
            Err(_) => {
                println!("{{\"version\":1,\"success\":false,\"error\":\"resource arguments must be valid UTF-8\"}}");
                std::process::exit(2);
            }
        };
        let status = app_agent::cli::resource_management::run_legacy(&arguments);
        std::process::exit(status);
    }
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--internal-self-update-worker"))
    {
        #[cfg(target_os = "macos")]
        std::process::exit(osxutility_update_worker::run_worker());
        #[cfg(not(target_os = "macos"))]
        {
            eprintln!("The self-update helper is only available on macOS.");
            std::process::exit(2);
        }
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--menu-bar-agent")) {
        #[cfg(target_os = "macos")]
        if let Err(error) = menu_bar_agent::run() {
            eprintln!("OSXUtility menu bar agent failed: {error}");
            std::process::exit(1);
        }
        #[cfg(not(target_os = "macos"))]
        {
            eprintln!("The menu bar agent is only available on macOS.");
            std::process::exit(2);
        }
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--machunt-report")) {
        let arguments = std::env::args_os().skip(2).collect::<Vec<_>>();
        std::process::exit(machunt_audit::run_cli(&arguments));
    }
    if let Err(error) = run_application() {
        eprintln!("OSXUtility failed to start: {error}");
        std::process::exit(1);
    }
}

fn run_application() -> eframe::Result<()> {
    let application_title = if cfg!(windows) {
        "AntiDefender"
    } else {
        "OSXUtility"
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([760.0, 500.0]),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    {
        let event_loop =
            winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
        finder_uninstall::install_application_delegate()
            .map_err(|error| eframe::Error::AppCreation(std::io::Error::other(error).into()))?;
        let mut app = eframe::create_native(
            application_title,
            options,
            Box::new(|creation_context| Ok(Box::new(UnifiedApp::new(&creation_context.egui_ctx)))),
            &event_loop,
        );
        event_loop.run_app(&mut app)?;
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    eframe::run_native(
        application_title,
        options,
        Box::new(|creation_context| Ok(Box::new(UnifiedApp::new(&creation_context.egui_ctx)))),
    )
}
