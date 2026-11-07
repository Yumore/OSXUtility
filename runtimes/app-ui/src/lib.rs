mod android_device_panel;
mod android_help_panel;
mod app;
pub(crate) mod background_task_center;
mod ccleaner_cache_migration_panel;
mod ccleaner_download_organizer_panel;
mod ccleaner_rule_estimate_panel;
mod ccleaner_softlink_panel;
mod ccleaner_space_usage_panel;
mod cjk_font;
mod engine_preferences;
mod engine_settings_panel;
mod font_settings_panel;
mod just_clean_c_drive_panel;
mod kudu_about_panel;
mod kudu_app_space_panel;
mod kudu_context_menu_panel;
pub mod kudu_cve_scanner_panel;
mod kudu_dashboard_panel;
mod kudu_debloater_panel;
mod kudu_disk_analyzer_panel;
mod kudu_disk_maintenance_panel;
mod kudu_downloads_review_panel;
pub mod kudu_driver_manager_panel;
mod kudu_duplicate_files_panel;
mod kudu_empty_folders_panel;
mod kudu_file_shredder_panel;
mod kudu_firewall_audit_panel;
mod kudu_game_mode_panel;
mod kudu_history_share_card;
mod kudu_history_share_panel;
mod kudu_invalid_shortcuts_panel;
mod kudu_large_files_panel;
pub mod kudu_malware_quarantine_panel;
mod kudu_network_cleanup_panel;
mod kudu_privacy_shield_panel;
mod kudu_recovery_panel;
mod kudu_registry_cleaner_panel;
mod kudu_schedule_runner;
mod kudu_schedules_panel;
mod kudu_settings_panel;
mod kudu_software_updater_panel;
mod kudu_storage_history_panel;
mod kudu_uninstaller_panel;
mod local_path_safety;
mod material;
mod navigation_icon;
mod operation_log_buffer;
mod operation_log_entry;
mod operation_log_panel;
mod responsive_layout;
mod window_icon;
mod windows_activation_panel;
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
