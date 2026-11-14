#[path = "features/android/android_device_panel.rs"]
mod android_device_panel;
#[path = "features/android/android_help_panel.rs"]
mod android_help_panel;
mod app;
#[path = "features/automation/background_task_center.rs"]
pub(crate) mod background_task_center;
#[path = "features/cleanup/ccleaner_cache_migration_panel.rs"]
mod ccleaner_cache_migration_panel;
#[path = "features/cleanup/ccleaner_download_organizer_panel.rs"]
mod ccleaner_download_organizer_panel;
#[path = "features/cleanup/ccleaner_rule_estimate_panel.rs"]
mod ccleaner_rule_estimate_panel;
#[path = "features/cleanup/ccleaner_softlink_panel.rs"]
mod ccleaner_softlink_panel;
#[path = "features/cleanup/ccleaner_space_usage_panel.rs"]
mod ccleaner_space_usage_panel;
#[path = "features/shared/cjk_font.rs"]
mod cjk_font;
pub(crate) use app_core::kudu_engine_preferences as engine_preferences;
#[path = "features/shared/engine_settings_panel.rs"]
mod engine_settings_panel;
#[path = "features/shared/font_settings_panel.rs"]
mod font_settings_panel;
#[path = "features/cleanup/just_clean_c_drive_panel.rs"]
mod just_clean_c_drive_panel;
#[path = "features/shared/kudu_about_panel.rs"]
mod kudu_about_panel;
#[path = "features/applications/kudu_app_space_panel.rs"]
mod kudu_app_space_panel;
#[path = "features/system/kudu_context_menu_panel.rs"]
mod kudu_context_menu_panel;
#[path = "features/security/kudu_cve_scanner_panel.rs"]
pub mod kudu_cve_scanner_panel;
#[path = "features/monitoring/kudu_dashboard_panel.rs"]
mod kudu_dashboard_panel;
#[path = "features/debloat/kudu_debloater_panel.rs"]
mod kudu_debloater_panel;
#[path = "features/storage/kudu_disk_analyzer_panel.rs"]
mod kudu_disk_analyzer_panel;
#[path = "features/storage/kudu_disk_maintenance_panel.rs"]
mod kudu_disk_maintenance_panel;
#[path = "features/storage/kudu_downloads_review_panel.rs"]
mod kudu_downloads_review_panel;
#[path = "features/system/kudu_driver_manager_panel.rs"]
pub mod kudu_driver_manager_panel;
#[path = "features/storage/kudu_duplicate_files_panel.rs"]
mod kudu_duplicate_files_panel;
#[path = "features/storage/kudu_empty_folders_panel.rs"]
mod kudu_empty_folders_panel;
#[path = "features/storage/kudu_file_shredder_panel.rs"]
mod kudu_file_shredder_panel;
#[path = "features/security/kudu_firewall_audit_panel.rs"]
mod kudu_firewall_audit_panel;
#[path = "features/automation/kudu_game_mode_panel.rs"]
mod kudu_game_mode_panel;
#[path = "features/monitoring/kudu_history_share_card.rs"]
mod kudu_history_share_card;
#[path = "features/monitoring/kudu_history_share_panel.rs"]
mod kudu_history_share_panel;
#[path = "features/cleanup/kudu_invalid_shortcuts_panel.rs"]
mod kudu_invalid_shortcuts_panel;
#[path = "features/storage/kudu_large_files_panel.rs"]
mod kudu_large_files_panel;
#[path = "features/security/kudu_malware_quarantine_panel.rs"]
pub mod kudu_malware_quarantine_panel;
#[path = "features/cleanup/kudu_network_cleanup_panel.rs"]
mod kudu_network_cleanup_panel;
#[path = "features/security/kudu_privacy_shield_panel.rs"]
mod kudu_privacy_shield_panel;
#[path = "features/system/kudu_recovery_panel.rs"]
mod kudu_recovery_panel;
#[path = "features/cleanup/kudu_registry_cleaner_panel.rs"]
mod kudu_registry_cleaner_panel;
#[path = "../../app-unified/src/features/automation/kudu_schedule_runner.rs"]
mod kudu_schedule_runner;
#[path = "features/automation/kudu_schedules_panel.rs"]
mod kudu_schedules_panel;
#[path = "features/shared/kudu_settings_panel.rs"]
mod kudu_settings_panel;
#[path = "features/updates/kudu_software_updater_panel.rs"]
mod kudu_software_updater_panel;
#[path = "features/storage/kudu_storage_history_panel.rs"]
mod kudu_storage_history_panel;
#[path = "features/applications/kudu_uninstaller_panel.rs"]
mod kudu_uninstaller_panel;
#[path = "features/shared/local_path_safety.rs"]
mod local_path_safety;
#[path = "features/shared/material.rs"]
mod material;
#[path = "features/shared/navigation_icon.rs"]
mod navigation_icon;
#[path = "features/shared/operation_log_buffer.rs"]
mod operation_log_buffer;
#[path = "features/shared/operation_log_entry.rs"]
mod operation_log_entry;
#[path = "features/shared/operation_log_panel.rs"]
mod operation_log_panel;
#[path = "features/shared/responsive_layout.rs"]
mod responsive_layout;
#[path = "features/shared/window_icon.rs"]
mod window_icon;
#[path = "features/system/windows_activation_panel.rs"]
mod windows_activation_panel;
#[path = "features/monitoring/workspace_dashboard.rs"]
mod workspace_dashboard;

pub use app::{AntiDefenderApp, AppServices};

pub fn run(services: AppServices) -> eframe::Result<()> {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1024.0, 576.0])
        .with_min_inner_size([820.0, 560.0]);
    if let Some(icon) = window_icon::load() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "AntiDefender",
        options,
        Box::new(move |creation_context| {
            cjk_font::install_default_font(&creation_context.egui_ctx);
            material::apply_material_theme(&creation_context.egui_ctx);
            Box::new(AntiDefenderApp::new(services))
        }),
    )
}
