use crate::gui_e2e::{Control, Target};
use crate::{loading, material_card, UnifiedApp};
#[cfg(windows)]
use app_core::drive_roots::DriveRootsProvider;
use eframe::egui;

#[cfg(windows)]
#[path = "full_disk_large_files_panel.rs"]
mod full_disk_large_files_panel;
#[cfg(windows)]
pub(super) use full_disk_large_files_panel::FullDiskLargeFilesPanel;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum CleanupTab {
    LargeFiles,
    Duplicates,
    EmptyFolders,
    OrphanedLeftovers,
    #[cfg(any(unix, windows))]
    KuduPrivacyTraces,
    #[cfg(target_os = "macos")]
    MacOsCaches,
    #[cfg(windows)]
    ApplicationCaches,
    #[cfg(windows)]
    WindowsClear,
    #[cfg(windows)]
    JustCleanCDrive,
    #[cfg(windows)]
    CcleanerRuleEstimate,
    #[cfg(windows)]
    CcleanerRuleManager,
    #[cfg(windows)]
    CcleanerRuleExecution,
    #[cfg(windows)]
    CcleanerRuleStore,
    #[cfg(windows)]
    CcleanerSpaceUsage,
    #[cfg(windows)]
    CcleanerDownloadOrganizer,
    #[cfg(windows)]
    CcleanerCacheMigration,
    #[cfg(windows)]
    CcleanerSoftlink,
    #[cfg(windows)]
    KuduLeftovers,
    #[cfg(any(unix, windows))]
    CleanupReceipts,
    #[cfg(unix)]
    KuduSystemCleanup,
    #[cfg(windows)]
    InvalidShortcuts,
    #[cfg(windows)]
    NetworkCleanup,
    #[cfg(windows)]
    RegistryCleaner,
    #[cfg(windows)]
    StaleUninstall,
    #[cfg(windows)]
    DiskAnalyzer,
    #[cfg(windows)]
    DiskMaintenance,
    #[cfg(windows)]
    DiskRepair,
    #[cfg(windows)]
    DownloadsReview,
    #[cfg(any(unix, windows))]
    StorageHistory,
    #[cfg(windows)]
    FileShredder,
    #[cfg(windows)]
    FullDiskLargeFiles,
}

impl UnifiedApp {
    pub(super) fn show_cleanup(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        let privacy_trace_description_key = "kudu_privacy_trace_description_windows";
        #[cfg(not(windows))]
        let privacy_trace_description_key = "kudu_privacy_trace_description";
        ui.heading(crate::language::text(
            self.preferences.language,
            "nav_cleanup",
        ));
        if let Some(notice) = &self.cleanup_path_action_notice {
            match notice {
                Ok(()) => {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(
                            self.preferences.language,
                            "cleanup_context_copy_succeeded",
                        ),
                    );
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(
                            self.preferences.language,
                            "cleanup_context_action_failed",
                        )
                        .replace("{error}", error),
                    );
                }
            }
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::KuduLeftovers {
            if !self.kudu_leftovers_tab_active {
                if self.kudu_leftovers_panel.is_busy() {
                    self.kudu_leftovers_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    self.kudu_leftovers_panel.refresh_on_entry();
                    self.kudu_leftovers_tab_active = true;
                }
            }
        } else {
            self.kudu_leftovers_tab_active = false;
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::CcleanerRuleEstimate {
            if !self.ccleaner_rule_estimate_tab_active {
                if self.ccleaner_rule_estimate_panel.is_busy() {
                    self.ccleaner_rule_estimate_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    self.ccleaner_rule_estimate_panel
                        .refresh_on_entry(false, self.ccleaner_rule_manager_panel.can_execute());
                    self.ccleaner_rule_estimate_tab_active = true;
                }
            }
        } else {
            self.ccleaner_rule_estimate_tab_active = false;
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::CcleanerRuleStore {
            if !self.ccleaner_rule_store_tab_active {
                if self.ccleaner_rule_store_panel.is_busy() {
                    self.ccleaner_rule_store_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    self.ccleaner_rule_store_panel.refresh_on_entry();
                    self.ccleaner_rule_store_tab_active = true;
                }
            }
        } else {
            self.ccleaner_rule_store_tab_active = false;
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::CcleanerSpaceUsage {
            if !self.ccleaner_space_usage_tab_active {
                if self.ccleaner_space_usage_panel.is_busy() {
                    self.ccleaner_space_usage_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    self.ccleaner_space_usage_panel
                        .refresh_on_entry(false, self.preferences.language);
                    self.ccleaner_space_usage_tab_active = true;
                }
            }
        } else {
            self.ccleaner_space_usage_tab_active = false;
            self.ccleaner_space_usage_panel.clear_entry_scan_pending();
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::CcleanerDownloadOrganizer {
            if !self.ccleaner_download_organizer_tab_active {
                if self.ccleaner_download_organizer_panel.is_busy() {
                    self.ccleaner_download_organizer_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    let local_drive_roots =
                        app_platform_windows::WindowsDriveRoots.available_roots();
                    self.ccleaner_download_organizer_panel.refresh_on_entry(
                        &local_drive_roots,
                        false,
                        self.preferences.language,
                    );
                    self.ccleaner_download_organizer_tab_active = true;
                }
            }
        } else {
            self.ccleaner_download_organizer_tab_active = false;
            self.ccleaner_download_organizer_panel
                .clear_entry_scan_pending();
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::CcleanerSoftlink {
            if !self.ccleaner_softlink_tab_active {
                if !self.ccleaner_softlink_panel.is_busy()
                    && !self.cleanup_busy()
                    && !self.security_operation_running()
                {
                    self.ccleaner_softlink_panel
                        .analyze_existing_paths_on_entry(self.preferences.language);
                }
                self.ccleaner_softlink_panel
                    .refresh_history_on_entry(self.preferences.language);
                self.ccleaner_softlink_tab_active = true;
            }
        } else {
            self.ccleaner_softlink_tab_active = false;
            self.ccleaner_softlink_panel.clear_entry_analysis_pending();
        }
        #[cfg(windows)]
        if self.cleanup_tab == CleanupTab::JustCleanCDrive {
            if !self.just_clean_c_drive_tab_active {
                if self.just_clean_c_drive_panel.is_busy() {
                    self.just_clean_c_drive_tab_active = true;
                } else if !self.cleanup_busy() && !self.security_operation_running() {
                    self.just_clean_c_drive_panel
                        .start_safe_preview_on_entry(self.preferences.language);
                    self.just_clean_c_drive_tab_active = true;
                }
            }
        } else {
            self.just_clean_c_drive_tab_active = false;
        }
        #[cfg(windows)]
        match self.cleanup_tab {
            CleanupTab::FullDiskLargeFiles => ui.label(crate::language::text(
                self.preferences.language,
                "full_disk_large_files_description",
            )),
            CleanupTab::ApplicationCaches => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_application_caches",
            )),
            CleanupTab::WindowsClear => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_windows_clear",
            )),
            CleanupTab::JustCleanCDrive => ui.label(crate::language::text(
                self.preferences.language,
                "just_clean_cdrive_description",
            )),
            CleanupTab::CcleanerRuleEstimate => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_rule_estimate",
            )),
            CleanupTab::CcleanerRuleManager => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_rule_manager",
            )),
            CleanupTab::CcleanerRuleExecution => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_rule_execution",
            )),
            CleanupTab::CcleanerRuleStore => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_rule_store",
            )),
            CleanupTab::CcleanerSpaceUsage => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_space_usage",
            )),
            CleanupTab::CcleanerDownloadOrganizer => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_download_organizer",
            )),
            CleanupTab::CcleanerCacheMigration => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_cache_migration",
            )),
            CleanupTab::CcleanerSoftlink => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_softlink",
            )),
            CleanupTab::KuduLeftovers => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_kudu_leftovers",
            )),
            CleanupTab::CleanupReceipts => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_receipts_overview",
            )),
            CleanupTab::InvalidShortcuts => ui.label(crate::language::text(
                self.preferences.language,
                "invalid_shortcuts_overview",
            )),
            CleanupTab::KuduPrivacyTraces => ui.label(crate::language::text(
                self.preferences.language,
                privacy_trace_description_key,
            )),
            CleanupTab::NetworkCleanup => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_network",
            )),
            CleanupTab::RegistryCleaner => ui.label(crate::language::text(
                self.preferences.language,
                "registry_cleaner_overview",
            )),
            CleanupTab::StaleUninstall => ui.label(crate::language::text(
                self.preferences.language,
                "stale_uninstall_description",
            )),
            CleanupTab::DiskAnalyzer => ui.label(crate::language::text(
                self.preferences.language,
                "disk_analyzer_overview",
            )),
            CleanupTab::DiskMaintenance => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_disk_maintenance_overview",
            )),
            CleanupTab::DiskRepair => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_disk_repair_overview",
            )),
            CleanupTab::DownloadsReview => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_downloads",
            )),
            CleanupTab::StorageHistory => ui.label(crate::language::text(
                self.preferences.language,
                "storage_history_overview",
            )),
            CleanupTab::FileShredder => ui.label(crate::language::text(
                self.preferences.language,
                "file_shredder_overview",
            )),
            CleanupTab::OrphanedLeftovers => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_orphaned_leftovers",
            )),
            _ => ui.label(
                crate::language::text(self.preferences.language, "cleanup_overview_folder_cleanup")
                    .replace("{trash}", crate::cleanup::trash_name()),
            ),
        };
        #[cfg(not(windows))]
        match self.cleanup_tab {
            #[cfg(any(unix, windows))]
            CleanupTab::KuduPrivacyTraces => ui.label(crate::language::text(
                self.preferences.language,
                privacy_trace_description_key,
            )),
            #[cfg(unix)]
            CleanupTab::KuduSystemCleanup => ui.label(crate::language::text(
                self.preferences.language,
                "kudu_system_cleanup_description",
            )),
            #[cfg(unix)]
            CleanupTab::CleanupReceipts => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_receipts_overview",
            )),
            #[cfg(unix)]
            CleanupTab::StorageHistory => ui.label(crate::language::text(
                self.preferences.language,
                "storage_history_overview",
            )),
            #[cfg(target_os = "macos")]
            CleanupTab::MacOsCaches => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_macos_caches",
            )),
            CleanupTab::OrphanedLeftovers => ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_overview_orphaned_leftovers",
            )),
            _ => ui.label(
                crate::language::text(self.preferences.language, "cleanup_overview_folder_cleanup")
                    .replace("{trash}", crate::cleanup::trash_name()),
            ),
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::LargeFiles,
                crate::language::text(self.preferences.language, "cleanup_tab_large_files"),
            )
            .e2e(Control::LargeFiles);
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::Duplicates,
                crate::language::text(self.preferences.language, "cleanup_tab_duplicates"),
            );
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::EmptyFolders,
                crate::language::text(self.preferences.language, "cleanup_tab_empty_folders"),
            )
            .e2e(Control::EmptyFolders);
            ui.add_enabled_ui(cfg!(target_os = "macos"), |ui| {
                ui.selectable_value(
                    &mut self.cleanup_tab,
                    CleanupTab::OrphanedLeftovers,
                    crate::language::text(
                        self.preferences.language,
                        "cleanup_tab_orphaned_leftovers",
                    ),
                );
            });
            #[cfg(target_os = "macos")]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::MacOsCaches,
                crate::language::text(self.preferences.language, "cleanup_tab_macos_caches"),
            );
            #[cfg(any(unix, windows))]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::KuduPrivacyTraces,
                crate::language::text(self.preferences.language, "kudu_privacy_trace_tab"),
            );
            #[cfg(unix)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::KuduSystemCleanup,
                crate::language::text(self.preferences.language, "kudu_system_cleanup_tab"),
            );
            #[cfg(any(unix, windows))]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CleanupReceipts,
                crate::language::text(self.preferences.language, "cleanup_receipts_tab"),
            );
            #[cfg(unix)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::StorageHistory,
                crate::language::text(self.preferences.language, "storage_history_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::FullDiskLargeFiles,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_tab_full_disk_large_files",
                ),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::ApplicationCaches,
                crate::language::text(self.preferences.language, "cleanup_tab_application_caches"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::WindowsClear,
                crate::language::text(self.preferences.language, "cleanup_tab_windows_clear"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::JustCleanCDrive,
                crate::language::text(self.preferences.language, "just_clean_cdrive_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerRuleEstimate,
                crate::language::text(self.preferences.language, "cleanup_tab_rule_size_estimate"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerRuleManager,
                crate::language::text(self.preferences.language, "cleanup_tab_rule_manager"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerRuleExecution,
                crate::language::text(self.preferences.language, "cleanup_tab_rule_execution"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerRuleStore,
                crate::language::text(self.preferences.language, "cleanup_tab_rule_store"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerSpaceUsage,
                crate::language::text(self.preferences.language, "cleanup_tab_disk_space"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerDownloadOrganizer,
                crate::language::text(self.preferences.language, "cleanup_tab_download_organizer"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerCacheMigration,
                crate::language::text(self.preferences.language, "cleanup_tab_cache_migration"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::CcleanerSoftlink,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_tab_cache_migration_links",
                ),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::KuduLeftovers,
                crate::language::text(self.preferences.language, "cleanup_tab_uninstall_leftovers"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::InvalidShortcuts,
                crate::language::text(self.preferences.language, "invalid_shortcuts_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::NetworkCleanup,
                crate::language::text(self.preferences.language, "cleanup_tab_network_cleanup"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::RegistryCleaner,
                crate::language::text(self.preferences.language, "registry_cleaner_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::StaleUninstall,
                crate::language::text(self.preferences.language, "stale_uninstall_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::DiskAnalyzer,
                crate::language::text(self.preferences.language, "disk_analyzer_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::DiskMaintenance,
                crate::language::text(self.preferences.language, "cleanup_tab_disk_maintenance"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::DiskRepair,
                crate::language::text(self.preferences.language, "cleanup_tab_disk_repair"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::DownloadsReview,
                crate::language::text(self.preferences.language, "cleanup_tab_downloads_review"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::StorageHistory,
                crate::language::text(self.preferences.language, "storage_history_tab"),
            );
            #[cfg(windows)]
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::FileShredder,
                crate::language::text(self.preferences.language, "file_shredder_tab"),
            );
        });
        ui.add_space(10.0);
        let show_folder_path = self.cleanup_tab != CleanupTab::OrphanedLeftovers;
        let show_folder_path = show_folder_path && self.cleanup_tab != CleanupTab::Duplicates;
        #[cfg(any(unix, windows))]
        let show_folder_path =
            show_folder_path && self.cleanup_tab != CleanupTab::KuduPrivacyTraces;
        #[cfg(windows)]
        let show_folder_path = show_folder_path
            && self.cleanup_tab != CleanupTab::ApplicationCaches
            && self.cleanup_tab != CleanupTab::WindowsClear
            && self.cleanup_tab != CleanupTab::JustCleanCDrive
            && self.cleanup_tab != CleanupTab::CcleanerRuleEstimate
            && self.cleanup_tab != CleanupTab::CcleanerRuleManager
            && self.cleanup_tab != CleanupTab::CcleanerRuleExecution
            && self.cleanup_tab != CleanupTab::CcleanerRuleStore
            && self.cleanup_tab != CleanupTab::CcleanerSpaceUsage
            && self.cleanup_tab != CleanupTab::CcleanerDownloadOrganizer
            && self.cleanup_tab != CleanupTab::CcleanerCacheMigration
            && self.cleanup_tab != CleanupTab::CcleanerSoftlink
            && self.cleanup_tab != CleanupTab::KuduLeftovers
            && self.cleanup_tab != CleanupTab::CleanupReceipts
            && self.cleanup_tab != CleanupTab::InvalidShortcuts
            && self.cleanup_tab != CleanupTab::NetworkCleanup
            && self.cleanup_tab != CleanupTab::RegistryCleaner
            && self.cleanup_tab != CleanupTab::StaleUninstall
            && self.cleanup_tab != CleanupTab::DiskAnalyzer
            && self.cleanup_tab != CleanupTab::DiskMaintenance
            && self.cleanup_tab != CleanupTab::DiskRepair
            && self.cleanup_tab != CleanupTab::DownloadsReview
            && self.cleanup_tab != CleanupTab::StorageHistory
            && self.cleanup_tab != CleanupTab::FileShredder;
        #[cfg(unix)]
        let show_folder_path = show_folder_path
            && self.cleanup_tab != CleanupTab::KuduSystemCleanup
            && self.cleanup_tab != CleanupTab::CleanupReceipts
            && self.cleanup_tab != CleanupTab::StorageHistory;
        #[cfg(windows)]
        let show_folder_path =
            show_folder_path && self.cleanup_tab != CleanupTab::FullDiskLargeFiles;
        #[cfg(target_os = "macos")]
        let show_folder_path = show_folder_path && self.cleanup_tab != CleanupTab::MacOsCaches;
        if show_folder_path {
            ui.horizontal(|ui| {
                ui.label(crate::language::text(
                    self.preferences.language,
                    "cleanup_folder_label",
                ));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.cleanup_path).hint_text(
                            crate::language::text(
                                self.preferences.language,
                                "cleanup_folder_path_hint",
                            ),
                        ),
                    )
                    .e2e(Control::ScanPath)
                    .changed()
                {
                    self.large_file_disk_profile = None;
                    self.large_file_profile_error = None;
                }
            });
        }
        let cleanup_busy = self.cleanup_busy();
        if self.cleanup_tab == CleanupTab::Duplicates {
            let previous_root_count = self.duplicate_scan_roots.len();
            self.duplicate_scan_roots.retain(|root| {
                crate::cleanup::duplicate_scan_root_guard(root)
                    == crate::cleanup::DuplicateSystemDriveGuard::Allowed
            });
            if self.duplicate_scan_roots.len() != previous_root_count {
                self.clear_duplicate_scan_results();
                self.duplicate_error =
                    Some(crate::cleanup::DUPLICATE_SCAN_ROOT_EXCLUDED.to_owned());
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    crate::language::text(
                        self.preferences.language,
                        "cleanup_duplicate_roots_count",
                    )
                    .replace("{count}", &self.duplicate_scan_roots.len().to_string()),
                );
                if ui
                    .add_enabled(
                        !cleanup_busy
                            && self.duplicate_scan_roots.len()
                                < crate::cleanup::MAX_DUPLICATE_SCAN_ROOTS,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_duplicate_roots_add",
                        )),
                    )
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                        let remaining = crate::cleanup::MAX_DUPLICATE_SCAN_ROOTS
                            .saturating_sub(self.duplicate_scan_roots.len());
                        let mut roots_changed = false;
                        let mut excluded_root = false;
                        for path in paths.into_iter().take(remaining) {
                            if crate::cleanup::duplicate_scan_root_guard(&path)
                                != crate::cleanup::DuplicateSystemDriveGuard::Allowed
                            {
                                excluded_root = true;
                                continue;
                            }
                            if !self.duplicate_scan_roots.contains(&path) {
                                self.duplicate_scan_roots.push(path);
                                roots_changed = true;
                            }
                        }
                        if roots_changed {
                            self.clear_duplicate_scan_results();
                        }
                        if excluded_root {
                            self.duplicate_error =
                                Some(crate::cleanup::DUPLICATE_SCAN_ROOT_EXCLUDED.to_owned());
                        }
                    }
                }
                if ui
                    .add_enabled(
                        !cleanup_busy,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_duplicate_roots_clear",
                        )),
                    )
                    .clicked()
                {
                    let default_root = crate::cleanup::default_scan_path();
                    let root = std::path::PathBuf::from(default_root);
                    let excluded_root = crate::cleanup::duplicate_scan_root_guard(&root)
                        != crate::cleanup::DuplicateSystemDriveGuard::Allowed;
                    let roots = if root.as_os_str().is_empty() || excluded_root {
                        Vec::new()
                    } else {
                        vec![root]
                    };
                    if self.duplicate_scan_roots != roots {
                        self.duplicate_scan_roots = roots;
                        self.clear_duplicate_scan_results();
                    }
                    if excluded_root {
                        self.duplicate_error =
                            Some(crate::cleanup::DUPLICATE_SCAN_ROOT_EXCLUDED.to_owned());
                    }
                }
            });
            let mut remove_root = None;
            egui::ScrollArea::vertical()
                .id_salt("cleanup_duplicate_scan_roots")
                .max_height(120.0)
                .show(ui, |ui| {
                    for (index, root) in self.duplicate_scan_roots.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.monospace(root.display().to_string());
                            if ui
                                .add_enabled(
                                    !cleanup_busy,
                                    egui::Button::new(crate::language::text(
                                        self.preferences.language,
                                        "cleanup_duplicate_roots_remove",
                                    )),
                                )
                                .clicked()
                            {
                                remove_root = Some(index);
                            }
                        });
                    }
                });
            if let Some(index) = remove_root {
                self.duplicate_scan_roots.remove(index);
                self.clear_duplicate_scan_results();
            }
        }
        ui.horizontal(|ui| match self.cleanup_tab {
            CleanupTab::LargeFiles => {
                ui.label(crate::language::text(
                    self.preferences.language,
                    "cleanup_minimum_size_mib",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.cleanup_minimum_mb).desired_width(100.0),
                );
                if ui
                    .add_enabled(
                        !cleanup_busy,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_scan_large_files",
                        )),
                    )
                    .e2e(Control::ScanLarge)
                    .clicked()
                {
                    self.start_large_file_scan();
                }
                if ui
                    .add_enabled(
                        !cleanup_busy,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_refresh_disk_profile",
                        )),
                    )
                    .clicked()
                {
                    self.start_large_file_profile_refresh();
                }
            }
            CleanupTab::Duplicates => {
                ui.label(crate::language::text(
                    self.preferences.language,
                    "cleanup_minimum_size_mib",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.duplicate_minimum_mb).desired_width(100.0),
                );
                if ui
                    .add_enabled(
                        !cleanup_busy && !self.duplicate_scan_roots.is_empty(),
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_find_duplicates",
                        )),
                    )
                    .clicked()
                {
                    self.start_duplicate_scan(self.preferences.language);
                }
            }
            CleanupTab::EmptyFolders => {
                if ui
                    .add_enabled(
                        !cleanup_busy,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_find_empty_folders",
                        )),
                    )
                    .e2e(Control::Scan)
                    .clicked()
                {
                    self.start_empty_folder_scan();
                }
            }
            CleanupTab::OrphanedLeftovers => {
                if ui
                    .add_enabled(
                        !cleanup_busy,
                        egui::Button::new(crate::language::text(
                            self.preferences.language,
                            "cleanup_scan_macos_leftovers",
                        )),
                    )
                    .clicked()
                {
                    self.start_orphan_scan();
                }
            }
            #[cfg(windows)]
            CleanupTab::FullDiskLargeFiles => {}
            #[cfg(windows)]
            CleanupTab::ApplicationCaches => {}
            #[cfg(windows)]
            CleanupTab::WindowsClear => {}
            #[cfg(windows)]
            CleanupTab::JustCleanCDrive => {}
            #[cfg(windows)]
            // Both panels render their own controls below the common toolbar.
            CleanupTab::CcleanerRuleEstimate | CleanupTab::CcleanerRuleExecution => {}
            #[cfg(windows)]
            CleanupTab::CcleanerRuleManager => {}
            #[cfg(windows)]
            CleanupTab::CcleanerRuleStore => {}
            #[cfg(windows)]
            CleanupTab::CcleanerSpaceUsage => {}
            #[cfg(windows)]
            CleanupTab::CcleanerDownloadOrganizer => {}
            #[cfg(windows)]
            CleanupTab::CcleanerCacheMigration => {}
            #[cfg(windows)]
            CleanupTab::CcleanerSoftlink => {}
            #[cfg(windows)]
            CleanupTab::KuduLeftovers => {}
            #[cfg(any(unix, windows))]
            CleanupTab::CleanupReceipts => {}
            #[cfg(unix)]
            CleanupTab::KuduSystemCleanup => {}
            #[cfg(windows)]
            CleanupTab::InvalidShortcuts => {}
            #[cfg(windows)]
            CleanupTab::NetworkCleanup => {}
            #[cfg(windows)]
            CleanupTab::RegistryCleaner => {}
            #[cfg(windows)]
            CleanupTab::StaleUninstall => {}
            #[cfg(windows)]
            CleanupTab::DiskAnalyzer => {}
            #[cfg(windows)]
            CleanupTab::DiskMaintenance => {}
            #[cfg(windows)]
            CleanupTab::DiskRepair => {}
            #[cfg(windows)]
            CleanupTab::DownloadsReview => {}
            #[cfg(windows)]
            CleanupTab::StorageHistory => {}
            #[cfg(unix)]
            CleanupTab::StorageHistory => {}
            #[cfg(windows)]
            CleanupTab::FileShredder => {}
            #[cfg(target_os = "macos")]
            CleanupTab::MacOsCaches => {}
            #[cfg(any(unix, windows))]
            CleanupTab::KuduPrivacyTraces => {}
        });
        if self.cleanup_tab == CleanupTab::LargeFiles {
            ui.horizontal(|ui| {
                let response = ui.add_enabled(
                    !cleanup_busy,
                    egui::Checkbox::new(
                        &mut self.skip_optional_large_files,
                        crate::language::text(
                            self.preferences.language,
                            "cleanup_skip_optional_large_files",
                        ),
                    ),
                );
                response.on_hover_text(crate::language::text(
                    self.preferences.language,
                    "cleanup_skip_optional_large_files_description",
                ));
            });
        }
        match self.cleanup_tab {
            #[cfg(any(unix, windows))]
            CleanupTab::KuduPrivacyTraces => self.kudu_privacy_traces_panel.show(
                ui,
                self.preferences.language,
                cleanup_busy || self.security_operation_running(),
            ),
            CleanupTab::LargeFiles => self.show_large_files(ui),
            CleanupTab::Duplicates => self.show_duplicates(ui),
            CleanupTab::EmptyFolders => self.show_empty_folders(ui),
            CleanupTab::OrphanedLeftovers => self.show_orphaned_leftovers(ui),
            #[cfg(windows)]
            CleanupTab::FullDiskLargeFiles => {
                let host_busy = self.cleanup_busy_excluding_full_disk_panel()
                    || self.kudu_schedule_execution_busy()
                    || self.security_operation_running();
                self.full_disk_large_files_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    &self.activity_task_handle,
                    host_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::ApplicationCaches => {
                let other_operations_busy = cleanup_busy || self.security_operation_running();
                let open_uninstaller = self.app_space.show(
                    ui,
                    self.preferences.language,
                    self.theme,
                    other_operations_busy,
                );
                while let Some((action, target, detail)) = self.app_space.take_history_event() {
                    self.record_automation_action(&action, &target, &detail);
                }
                if self.app_space.take_receipts_changed() {
                    self.kudu_cleanup_receipts.invalidate();
                }
                if let Some(name) = open_uninstaller {
                    self.windows_uninstaller_panel.set_search(name);
                    self.page = super::Page::WindowsUninstaller;
                }
            }
            #[cfg(windows)]
            CleanupTab::WindowsClear => {
                let other_operations_busy = self.cleanup_busy_excluding_windows_clear()
                    || self.security_operation_running_excluding_windows_clear();
                self.windows_clear_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::JustCleanCDrive => {
                let other_operations_busy = self.cleanup_busy_excluding_specialized_panels()
                    || self.security_operation_running();
                let theme = self.theme;
                let language = self.preferences.language;
                let panel = &mut self.just_clean_c_drive_panel;
                material_card(ui, theme, |ui| {
                    panel.render(ui, language, other_operations_busy)
                });
                for (action, target, detail) in panel.take_history_events() {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::CcleanerRuleEstimate => self.ccleaner_rule_estimate_panel.show(
                ui,
                self.theme,
                self.preferences.language,
                self.ccleaner_rule_manager_panel.can_execute(),
                cleanup_busy || self.security_operation_running(),
            ),
            #[cfg(windows)]
            CleanupTab::CcleanerRuleManager => {
                let operations_busy = self.cleanup_busy() || self.security_operation_running();
                let estimated_sizes = self
                    .ccleaner_rule_estimate_panel
                    .size_estimates_by_identity();
                let changed = self.ccleaner_rule_manager_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    self.preferences.ccleaner_auto_save,
                    operations_busy,
                    &estimated_sizes,
                );
                if changed {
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
            CleanupTab::CcleanerRuleExecution => {
                let rules = self.ccleaner_rule_manager_panel.ordered_rules();
                let rules_saved = self.ccleaner_rule_manager_panel.can_execute();
                let operations_busy = self.cleanup_busy() || self.security_operation_running();
                self.ccleaner_rule_execution_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    &rules,
                    rules_saved,
                    operations_busy,
                );
                if let Some((action, target, detail)) =
                    self.ccleaner_rule_execution_panel.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::CcleanerRuleStore => self.ccleaner_rule_store_panel.show(
                ui,
                self.theme,
                self.preferences.language,
                cleanup_busy || self.security_operation_running(),
            ),
            #[cfg(windows)]
            CleanupTab::CcleanerSpaceUsage => self.ccleaner_space_usage_panel.show(
                ui,
                self.theme,
                self.preferences.language,
                cleanup_busy || self.security_operation_running(),
            ),
            #[cfg(windows)]
            CleanupTab::CcleanerDownloadOrganizer => {
                self.ccleaner_download_organizer_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    cleanup_busy || self.security_operation_running(),
                );
                for (action, target, detail) in
                    self.ccleaner_download_organizer_panel.take_history_events()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::CcleanerSoftlink => {
                self.ccleaner_softlink_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    cleanup_busy || self.security_operation_running(),
                );
                for (action, target, detail) in self
                    .ccleaner_softlink_panel
                    .take_history_events(self.preferences.language)
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::CcleanerCacheMigration => {
                self.ccleaner_cache_migration_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    cleanup_busy || self.security_operation_running(),
                );
                let action = self.ccleaner_cache_migration_panel.take_action();
                for (action, target, detail) in self
                    .ccleaner_cache_migration_panel
                    .take_history_events(self.preferences.language)
                {
                    self.record_automation_action(&action, &target, &detail);
                }
                if let Some(
                    crate::ccleaner_cache_migration_panel::CcleanerCachePanelAction::PrepareSoftlink {
                        source_path,
                        destination_parent,
                        is_directory,
                    },
                ) = action
                {
                    self.ccleaner_softlink_panel.prepare_from_cache_candidate(
                        source_path,
                        destination_parent,
                        is_directory,
                    );
                    self.cleanup_tab = CleanupTab::CcleanerSoftlink;
                }
            }
            #[cfg(windows)]
            CleanupTab::KuduLeftovers => self.kudu_leftovers_panel.show(
                ui,
                self.theme,
                self.preferences.language,
                cleanup_busy || self.security_operation_running(),
            ),
            #[cfg(any(unix, windows))]
            CleanupTab::CleanupReceipts => {
                #[cfg(windows)]
                let other_operations_busy =
                    self.app_space.busy() || self.security_operation_running();
                #[cfg(unix)]
                let other_operations_busy =
                    self.posix_system_cleanup_panel.busy() || self.security_operation_running();
                self.kudu_cleanup_receipts.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                    &mut self.kudu_history_share_panel,
                );
                while let Some((action, target, detail)) =
                    self.kudu_cleanup_receipts.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
                while let Some((execution, receipt)) =
                    self.kudu_cleanup_receipts.take_retry_result()
                {
                    #[cfg(windows)]
                    self.app_space.apply_retry_result(
                        self.preferences.language,
                        execution,
                        receipt,
                    );
                    #[cfg(unix)]
                    self.posix_system_cleanup_panel.apply_retry_result(
                        self.preferences.language,
                        execution,
                        receipt,
                    );
                }
            }
            #[cfg(unix)]
            CleanupTab::KuduSystemCleanup => {
                self.posix_system_cleanup_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    cleanup_busy || self.security_operation_running(),
                );
                while let Some((action, target, detail)) =
                    self.posix_system_cleanup_panel.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
                if self.posix_system_cleanup_panel.take_receipts_changed() {
                    self.kudu_cleanup_receipts.invalidate();
                }
            }
            #[cfg(windows)]
            CleanupTab::InvalidShortcuts => {
                let other_operations_busy = self.cleanup_busy_excluding_invalid_shortcuts()
                    || self.security_operation_running();
                self.kudu_invalid_shortcuts_panel.render(
                    ui,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::NetworkCleanup => {
                let other_operations_busy = self.cleanup_busy_excluding_network_cleanup()
                    || self.security_operation_running();
                self.kudu_network_cleanup_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
                while let Some((action, target, detail)) =
                    self.kudu_network_cleanup_panel.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::RegistryCleaner => {
                let other_operations_busy = self.cleanup_busy_excluding_registry_cleaner()
                    || self.security_operation_running();
                self.kudu_registry_cleaner_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
                while let Some((action, target, detail)) =
                    self.kudu_registry_cleaner_panel.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::StaleUninstall => {
                self.stale_uninstall_panel
                    .show(ui, self.theme, self.preferences.language)
            }
            #[cfg(windows)]
            CleanupTab::DiskAnalyzer => {
                let other_operations_busy = self.cleanup_busy_excluding_disk_analyzer()
                    || self.security_operation_running();
                self.kudu_disk_analyzer_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::DiskMaintenance => {
                let other_operations_busy = self.cleanup_busy_excluding_disk_maintenance()
                    || self.security_operation_running();
                self.kudu_disk_maintenance_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::DiskRepair => {
                let other_operations_busy =
                    self.cleanup_busy_excluding_disk_repair() || self.security_operation_running();
                self.kudu_disk_repair_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(windows)]
            CleanupTab::DownloadsReview => {
                let other_operations_busy = self.cleanup_busy_excluding_downloads_review()
                    || self.security_operation_running();
                self.kudu_downloads_review_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
                for event in self
                    .kudu_downloads_review_panel
                    .take_history_events(self.preferences.language)
                {
                    self.record_automation_action(&event.action, &event.target, &event.detail);
                }
            }
            #[cfg(windows)]
            CleanupTab::StorageHistory => {
                let other_operations_busy = self.cleanup_busy_excluding_storage_history()
                    || self.security_operation_running();
                self.kudu_storage_history_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
            }
            #[cfg(unix)]
            CleanupTab::StorageHistory => self.kudu_storage_history_panel.render(
                ui,
                self.theme,
                self.preferences.language,
                self.cleanup_busy_excluding_storage_history() || self.security_operation_running(),
            ),
            #[cfg(windows)]
            CleanupTab::FileShredder => {
                let other_operations_busy = self.cleanup_busy_excluding_file_shredder()
                    || self.security_operation_running();
                self.kudu_file_shredder_panel.render(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
                for event in self.kudu_file_shredder_panel.take_history_events() {
                    self.record_automation_action(&event.action, &event.target, &event.detail);
                }
            }
            #[cfg(target_os = "macos")]
            CleanupTab::MacOsCaches => {
                let other_operations_busy = cleanup_busy || self.security_operation_running();
                self.macos_cache_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                    other_operations_busy,
                );
                while let Some((action, target, detail)) =
                    self.macos_cache_panel.take_history_event()
                {
                    self.record_automation_action(&action, &target, &detail);
                }
            }
        }
    }

    fn show_orphaned_leftovers(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::language::text(
            self.preferences.language,
            "cleanup_orphan_description",
        ));
        if self.pending_orphan_scan.is_some() {
            loading(
                ui,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_scan_orphaned_leftovers",
                ),
            );
        }
        if self.pending_orphan_trash.is_some() {
            loading(
                ui,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_move_orphaned_leftover_to_trash",
                ),
            );
        }
        if let Some(error) = &self.orphan_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.orphan_trash_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        let Some((candidates, total, skipped, truncated)) = &self.orphan_report else {
            return;
        };
        ui.add_space(10.0);
        ui.label(
            crate::language::text(self.preferences.language, "cleanup_orphan_summary")
                .replace("{total}", &total.to_string())
                .replace("{shown}", &candidates.len().to_string()),
        );
        if *skipped > 0 {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(self.preferences.language, "cleanup_orphan_skipped_warning")
                    .replace("{count}", &skipped.to_string()),
            );
        }
        if *truncated {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(
                    self.preferences.language,
                    "cleanup_orphan_truncated_warning",
                ),
            );
        }
        let mut selected = None;
        let mut path_action = None;
        let busy = self.cleanup_busy();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for candidate in candidates {
                material_card(ui, self.theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&candidate.name);
                        ui.label(format!(
                            "{} · {:.1} MiB",
                            orphaned_category_label(self.preferences.language, candidate.category),
                            candidate.size_bytes as f64 / 1_048_576.0
                        ));
                    });
                    ui.small(&candidate.bundle_identifier);
                    show_cleanup_path_context_menu(
                        ui,
                        &candidate.path,
                        self.preferences.language,
                        &mut path_action,
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                crate::language::text(
                                    self.preferences.language,
                                    "cleanup_orphan_move_to_trash",
                                )
                                .replace("{trash}", crate::cleanup::trash_name()),
                            ),
                        )
                        .clicked()
                    {
                        selected = Some(candidate.clone());
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some((action, path)) = path_action {
            self.apply_cleanup_path_action(ui.ctx(), action, path);
        }
        if let Some(candidate) = selected {
            self.confirm_orphan_trash = Some(candidate);
        }
    }

    pub(super) fn show_orphan_trash_confirmation(&mut self, context: &egui::Context) {
        let Some(candidate) = self.confirm_orphan_trash.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new(crate::language::text(
            self.preferences.language,
            "cleanup_orphan_confirm_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.strong(&candidate.bundle_identifier);
            ui.label(format!(
                "{} · {:.1} MiB",
                orphaned_category_label(self.preferences.language, candidate.category),
                candidate.size_bytes as f64 / 1_048_576.0
            ));
            ui.monospace(candidate.path.display().to_string());
            if candidate.category == "Group Containers" {
                ui.label(crate::language::text(
                    self.preferences.language,
                    "cleanup_orphan_group_container_recheck",
                ));
            } else {
                ui.label(crate::language::text(
                    self.preferences.language,
                    "cleanup_orphan_item_recheck",
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        self.preferences.language,
                        "cleanup_action_cancel",
                    ))
                    .clicked()
                {
                    self.confirm_orphan_trash = None;
                }
                confirm = ui
                    .add_enabled(
                        !self.cleanup_busy(),
                        egui::Button::new(
                            crate::language::text(
                                self.preferences.language,
                                "cleanup_action_move_to_trash",
                            )
                            .replace("{trash}", crate::cleanup::trash_name()),
                        ),
                    )
                    .clicked();
            });
        });
        if !open {
            self.confirm_orphan_trash = None;
        }
        if confirm {
            self.confirm_orphan_trash = None;
            self.start_orphan_trash(candidate);
        }
    }

    fn show_empty_folders(&mut self, ui: &mut egui::Ui) {
        if self.pending_empty_folder_scan.is_some() {
            loading(
                ui,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_scan_empty_folders",
                ),
            );
        }
        if self.pending_empty_folder_trash.is_some() {
            loading(
                ui,
                &crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_move_empty_folder_to_trash",
                )
                .replace("{trash}", crate::cleanup::trash_name()),
            );
        }
        if let Some(error) = &self.empty_folder_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.empty_folder_trash_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        let Some(report) = &self.empty_folder_report else {
            return;
        };
        ui.add_space(12.0);
        ui.label(
            crate::language::text(self.preferences.language, "cleanup_empty_folder_summary")
                .replace("{count}", &report.total_count.to_string()),
        );
        if report.skipped_directories > 0 {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(
                    self.preferences.language,
                    "cleanup_unreadable_items_warning",
                )
                .replace("{count}", &report.skipped_directories.to_string()),
            );
        }
        if report.folders.len() < report.total_count {
            ui.small(
                crate::language::text(self.preferences.language, "cleanup_showing_first_folders")
                    .replace("{count}", &report.folders.len().to_string()),
            );
        }
        let mut selected = None;
        let mut path_action = None;
        let busy = self.cleanup_busy();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for folder in &report.folders {
                material_card(ui, self.theme, |ui| {
                    ui.strong(folder.file_name().unwrap_or_default().to_string_lossy());
                    show_cleanup_path_context_menu(
                        ui,
                        folder,
                        self.preferences.language,
                        &mut path_action,
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                crate::language::text(
                                    self.preferences.language,
                                    "cleanup_action_review_move_to_trash",
                                )
                                .replace("{trash}", crate::cleanup::trash_name()),
                            ),
                        )
                        .e2e(Control::ReviewTrash)
                        .clicked()
                    {
                        selected = Some(folder.clone());
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some((action, path)) = path_action {
            self.apply_cleanup_path_action(ui.ctx(), action, path);
        }
        if let Some(folder) = selected {
            self.confirm_empty_folder_trash = Some(folder);
        }
    }

    pub(super) fn show_empty_folder_confirmation(&mut self, context: &egui::Context) {
        let Some(folder) = self.confirm_empty_folder_trash.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new(
            crate::language::text(self.preferences.language, "cleanup_move_empty_folder_title")
                .replace("{trash}", crate::cleanup::trash_name()),
        )
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(folder.display().to_string());
            ui.label(
                crate::language::text(
                    self.preferences.language,
                    "cleanup_recheck_folder_before_trash",
                )
                .replace("{trash}", crate::cleanup::trash_name()),
            );
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        self.preferences.language,
                        "cleanup_action_cancel",
                    ))
                    .e2e(Control::CancelTrash)
                    .clicked()
                {
                    self.confirm_empty_folder_trash = None;
                }
                confirm = ui
                    .add_enabled(
                        !self.cleanup_busy(),
                        egui::Button::new(
                            crate::language::text(
                                self.preferences.language,
                                "cleanup_action_move_to_trash",
                            )
                            .replace("{trash}", crate::cleanup::trash_name()),
                        ),
                    )
                    .e2e(Control::ConfirmTrash)
                    .clicked();
            });
        });
        if !open {
            self.confirm_empty_folder_trash = None;
        }
        if confirm {
            self.confirm_empty_folder_trash = None;
            self.start_empty_folder_trash(folder);
        }
    }

    fn show_large_files(&mut self, ui: &mut egui::Ui) {
        if self.pending_cleanup_scan.is_some() {
            loading(
                ui,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_scan_large_files",
                ),
            );
        }
        if self.pending_large_file_profile_refresh.is_some() {
            loading(
                ui,
                crate::language::text(self.preferences.language, "cleanup_disk_profile_refreshing"),
            );
        }
        if let Some(profile) = self
            .large_file_disk_profile
            .as_ref()
            .filter(|profile| profile.requested_path == self.cleanup_path.trim())
        {
            ui.small(
                crate::language::text(self.preferences.language, "cleanup_disk_profile_summary")
                    .replace(
                        "{type}",
                        crate::language::text(
                            self.preferences.language,
                            profile.media_kind.label_key(),
                        ),
                    )
                    .replace("{workers}", &profile.workers.to_string()),
            );
            if profile.force_refreshed && profile.cache_warning.is_none() {
                ui.colored_label(
                    app_material::success(),
                    crate::language::text(
                        self.preferences.language,
                        "cleanup_disk_profile_refreshed",
                    ),
                );
            }
        }
        if let Some(error) = &self.large_file_profile_error {
            ui.colored_label(
                app_material::warning(),
                format!(
                    "{} {error}",
                    crate::language::text(
                        self.preferences.language,
                        "cleanup_disk_profile_cache_warning"
                    )
                ),
            );
        }
        if self.pending_large_file_trash.is_some() {
            loading(
                ui,
                &crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_move_file_to_trash",
                )
                .replace("{trash}", crate::cleanup::trash_name()),
            );
        }
        if let Some(error) = &self.cleanup_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.large_file_trash_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        let Some(report) = &self.cleanup_report else {
            return;
        };
        ui.add_space(12.0);
        let (total, unit) = if report.matching_bytes >= 1_073_741_824 {
            (report.matching_bytes as f64 / 1_073_741_824.0, "GiB")
        } else {
            (report.matching_bytes as f64 / 1_048_576.0, "MiB")
        };
        ui.label(
            crate::language::text(self.preferences.language, "cleanup_large_files_summary")
                .replace("{count}", &report.matching_count.to_string())
                .replace("{total}", &format!("{total:.1}"))
                .replace("{unit}", unit),
        );
        if report.skipped_directories > 0 {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(
                    self.preferences.language,
                    "cleanup_unreadable_folders_warning",
                )
                .replace("{count}", &report.skipped_directories.to_string()),
            );
        }
        if report.files.len() < report.matching_count {
            ui.label(
                crate::language::text(self.preferences.language, "cleanup_showing_largest_files")
                    .replace("{count}", &report.files.len().to_string()),
            );
        }
        let mut selected = None;
        let mut path_action = None;
        let busy = self.cleanup_busy();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for file in &report.files {
                material_card(ui, self.theme, |ui| {
                    ui.strong(file.path.file_name().unwrap_or_default().to_string_lossy());
                    ui.small(format!("{:.1} MiB", file.size as f64 / 1_048_576.0));
                    show_cleanup_path_context_menu(
                        ui,
                        &file.path,
                        self.preferences.language,
                        &mut path_action,
                    );
                    if ui
                        .add_enabled(
                            !busy && file.modified.is_some(),
                            egui::Button::new(
                                crate::language::text(
                                    self.preferences.language,
                                    "cleanup_action_review_move_to_trash",
                                )
                                .replace("{trash}", crate::cleanup::trash_name()),
                            ),
                        )
                        .e2e(Control::ReviewLarge)
                        .clicked()
                    {
                        selected = Some(file.clone());
                    }
                    if file.modified.is_none() {
                        ui.small(crate::language::text(
                            self.preferences.language,
                            "cleanup_file_mtime_unavailable",
                        ));
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some((action, path)) = path_action {
            self.apply_cleanup_path_action(ui.ctx(), action, path);
        }
        if let Some(file) = selected {
            self.confirm_large_file_trash = Some(file);
        }
    }

    fn start_large_file_profile_refresh(&mut self) {
        if self.cleanup_busy() || self.pending_large_file_profile_refresh.is_some() {
            return;
        }
        let path = self.cleanup_path.clone();
        let worker_path = path.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::disk_scan_profile::refresh_profile_for_path(
                &worker_path,
            ));
        });
        self.large_file_disk_profile = None;
        self.large_file_profile_error = None;
        self.pending_large_file_profile_refresh = Some((path, receiver));
    }

    pub(super) fn show_large_file_confirmation(&mut self, context: &egui::Context) {
        let Some(file) = self.confirm_large_file_trash.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new(
            crate::language::text(self.preferences.language, "cleanup_move_large_file_title")
                .replace("{trash}", crate::cleanup::trash_name()),
        )
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(format!(
                "{:.1} MiB · {}",
                file.size as f64 / 1_048_576.0,
                file.path.display()
            ));
            ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_recheck_file_before_trash",
            ));
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        self.preferences.language,
                        "cleanup_action_cancel",
                    ))
                    .e2e(Control::CancelLarge)
                    .clicked()
                {
                    self.confirm_large_file_trash = None;
                }
                confirm = ui
                    .add_enabled(
                        !self.cleanup_busy(),
                        egui::Button::new(
                            crate::language::text(
                                self.preferences.language,
                                "cleanup_action_move_to_trash",
                            )
                            .replace("{trash}", crate::cleanup::trash_name()),
                        ),
                    )
                    .e2e(Control::ConfirmLarge)
                    .clicked();
            });
        });
        if !open {
            self.confirm_large_file_trash = None;
        }
        if confirm {
            self.confirm_large_file_trash = None;
            self.start_large_file_trash(file);
        }
    }

    fn show_duplicates(&mut self, ui: &mut egui::Ui) {
        if self.pending_duplicate_scan.is_some() {
            loading(
                ui,
                crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_hash_duplicate_candidates",
                ),
            );
        }
        if self.pending_duplicate_trash.is_some() {
            loading(
                ui,
                &crate::language::text(
                    self.preferences.language,
                    "cleanup_loading_move_duplicate_to_trash",
                )
                .replace("{trash}", crate::cleanup::trash_name()),
            );
        }
        if let Some(error) = &self.duplicate_error {
            let message = if error == crate::cleanup::DUPLICATE_SCAN_ROOT_EXCLUDED {
                crate::language::text(
                    self.preferences.language,
                    "cleanup_duplicate_scan_roots_excluded",
                )
            } else {
                error
            };
            ui.colored_label(app_material::error(), message);
        }
        if let Some(notice) = &self.duplicate_trash_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        let Some(report) = &self.duplicate_report else {
            return;
        };
        ui.add_space(12.0);
        let summary = if report.total_groups == 1 {
            crate::language::text(
                self.preferences.language,
                "cleanup_duplicate_groups_summary_one",
            )
            .replace("{files}", &report.scanned_files.to_string())
        } else {
            crate::language::text(
                self.preferences.language,
                "cleanup_duplicate_groups_summary_many",
            )
            .replace("{groups}", &report.total_groups.to_string())
            .replace("{files}", &report.scanned_files.to_string())
        };
        ui.label(summary);
        if report.groups.len() < report.total_groups {
            ui.label(
                crate::language::text(
                    self.preferences.language,
                    "cleanup_showing_largest_duplicate_groups",
                )
                .replace("{count}", &report.groups.len().to_string()),
            );
        }
        if report.skipped_directories > 0 || report.hash_failures > 0 {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(self.preferences.language, "cleanup_duplicate_scan_warning")
                    .replace("{folders}", &report.skipped_directories.to_string())
                    .replace("{files}", &report.hash_failures.to_string()),
            );
        }
        let mut selected: Option<(
            crate::cleanup::DuplicateFile,
            crate::cleanup::DuplicateFile,
            [u8; 32],
        )> = None;
        let mut path_action = None;
        let busy = self.cleanup_busy();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for group in &report.groups {
                material_card(ui, self.theme, |ui| {
                    ui.strong(
                        crate::language::text(
                            self.preferences.language,
                            "cleanup_duplicate_group_heading",
                        )
                        .replace("{copies}", &group.files.len().to_string())
                        .replace(
                            "{size}",
                            &format!("{:.1}", group.reclaimable_bytes as f64 / 1_048_576.0),
                        ),
                    );
                    if let Some(keeper) = group.files.first() {
                        let keeper_root_valid = report
                            .roots
                            .get(keeper.root_index)
                            .is_some_and(|root| root == &keeper.scan_root);
                        ui.small(crate::language::text(
                            self.preferences.language,
                            "cleanup_label_keep",
                        ));
                        show_cleanup_path_context_menu(
                            ui,
                            &keeper.path,
                            self.preferences.language,
                            &mut path_action,
                        );
                        for file in group.files.iter().skip(1) {
                            let roots_valid = keeper_root_valid
                                && report
                                    .roots
                                    .get(file.root_index)
                                    .is_some_and(|root| root == &file.scan_root);
                            let system_drive_guard =
                                crate::cleanup::duplicate_candidate_system_drive_guard(&file.path);
                            ui.horizontal(|ui| {
                                show_cleanup_path_context_menu(
                                    ui,
                                    &file.path,
                                    self.preferences.language,
                                    &mut path_action,
                                );
                                if ui
                                    .add_enabled(
                                        !busy
                                            && roots_valid
                                            && system_drive_guard
                                                == crate::cleanup::DuplicateSystemDriveGuard::Allowed,
                                        egui::Button::new(
                                            crate::language::text(
                                                self.preferences.language,
                                                "cleanup_action_review_move_to_trash",
                                            )
                                            .replace("{trash}", crate::cleanup::trash_name()),
                                        ),
                                    )
                                    .clicked()
                                {
                                    selected = Some((keeper.clone(), file.clone(), group.sha256));
                                }
                                match system_drive_guard {
                                    crate::cleanup::DuplicateSystemDriveGuard::Allowed => {}
                                    crate::cleanup::DuplicateSystemDriveGuard::Protected => {
                                        ui.small(crate::language::text(
                                            self.preferences.language,
                                            "cleanup_duplicate_system_drive_protected",
                                        ));
                                    }
                                    crate::cleanup::DuplicateSystemDriveGuard::Indeterminate => {
                                        ui.small(crate::language::text(
                                            self.preferences.language,
                                            "cleanup_duplicate_system_drive_unknown",
                                        ));
                                    }
                                }
                            });
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some((action, path)) = path_action {
            self.apply_cleanup_path_action(ui.ctx(), action, path);
        }
        if let Some(selection) = selected {
            self.confirm_duplicate_trash = Some(selection);
        }
    }

    fn clear_duplicate_scan_results(&mut self) {
        self.duplicate_report = None;
        self.duplicate_error = None;
        self.duplicate_trash_notice = None;
        self.confirm_duplicate_trash = None;
    }

    pub(super) fn show_duplicate_confirmation(&mut self, context: &egui::Context) {
        let Some((keeper, candidate, hash)) = self.confirm_duplicate_trash.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new(
            crate::language::text(self.preferences.language, "cleanup_move_duplicate_title")
                .replace("{trash}", crate::cleanup::trash_name()),
        )
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(format!(
                "{}: {}",
                crate::language::text(self.preferences.language, "cleanup_label_keep"),
                keeper.path.display()
            ));
            ui.label(format!(
                "{}: {} ({:.1} MiB)",
                crate::language::text(self.preferences.language, "cleanup_label_move_candidate",),
                candidate.path.display(),
                candidate.size as f64 / 1_048_576.0
            ));
            ui.label(crate::language::text(
                self.preferences.language,
                "cleanup_duplicate_recheck_before_trash",
            ));
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        self.preferences.language,
                        "cleanup_action_cancel",
                    ))
                    .clicked()
                {
                    self.confirm_duplicate_trash = None;
                }
                confirm = ui
                    .add_enabled(
                        !self.cleanup_busy(),
                        egui::Button::new(
                            crate::language::text(
                                self.preferences.language,
                                "cleanup_action_move_to_trash",
                            )
                            .replace("{trash}", crate::cleanup::trash_name()),
                        ),
                    )
                    .clicked();
            });
        });
        if !open {
            self.confirm_duplicate_trash = None;
        }
        if confirm {
            self.confirm_duplicate_trash = None;
            self.start_duplicate_trash(keeper, candidate, hash, self.preferences.language);
        }
    }

    fn apply_cleanup_path_action(
        &mut self,
        context: &egui::Context,
        action: crate::file_context_actions::FileContextAction,
        path: std::path::PathBuf,
    ) {
        match action {
            crate::file_context_actions::FileContextAction::Copy => {
                context.copy_text(path.display().to_string());
                self.cleanup_path_action_notice = Some(Ok(()));
            }
            action => {
                let result = crate::file_context_actions::execute(action, &path);
                if result
                    .as_ref()
                    .err()
                    .is_some_and(|error| error.starts_with("Could not start "))
                {
                    self.record_session_error(
                        "Open cleanup item in file manager",
                        "The system file manager could not be started.",
                        3,
                    );
                }
                self.cleanup_path_action_notice = match result {
                    Ok(()) => None,
                    Err(error) => Some(Err(error)),
                };
            }
        }
    }
}

fn show_cleanup_path_context_menu(
    ui: &mut egui::Ui,
    path: &std::path::Path,
    language: crate::language::Language,
    action: &mut Option<(crate::file_context_actions::FileContextAction, std::path::PathBuf)>,
) {
    let response = ui.small(path.display().to_string());
    response.context_menu(|ui| {
        if ui
            .button(crate::language::text(language, "cleanup_context_copy_path"))
            .clicked()
        {
            *action = Some((
                crate::file_context_actions::FileContextAction::Copy,
                path.to_path_buf(),
            ));
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                path.is_file(),
                egui::Button::new(crate::language::text(
                    language,
                    "cleanup_context_open_file",
                )),
            )
            .clicked()
        {
            *action = Some((
                crate::file_context_actions::FileContextAction::Open,
                path.to_path_buf(),
            ));
            ui.close();
        }
        if ui
            .add_enabled(
                path.exists(),
                egui::Button::new(crate::language::text(
                    language,
                    "cleanup_context_reveal_path",
                )),
            )
            .clicked()
        {
            *action = Some((
                crate::file_context_actions::FileContextAction::Reveal,
                path.to_path_buf(),
            ));
            ui.close();
        }
    });
}

fn orphaned_category_label(
    language: crate::language::Language,
    category: &'static str,
) -> &'static str {
    let key = match category {
        "Caches" => "cleanup_orphan_category_caches",
        "Logs" => "cleanup_orphan_category_logs",
        "Application Support" => "cleanup_orphan_category_application_support",
        "Containers" => "cleanup_orphan_category_containers",
        "Preferences" => "cleanup_orphan_category_preferences",
        "Preferences by Host" => "cleanup_orphan_category_preferences_by_host",
        "Saved Application State" => "cleanup_orphan_category_saved_state",
        "Application Scripts" => "cleanup_orphan_category_application_scripts",
        "HTTPStorages" => "cleanup_orphan_category_http_storages",
        "Cookies" => "cleanup_orphan_category_cookies",
        "WebKit" => "cleanup_orphan_category_webkit",
        "Launch Agents" => "cleanup_orphan_category_launch_agents",
        "Group Containers" => "cleanup_orphan_category_group_containers",
        _ => return category,
    };
    crate::language::text(language, key)
}
