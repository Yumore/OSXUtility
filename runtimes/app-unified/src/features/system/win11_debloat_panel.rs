use app_core::win11_debloat::{
    apply_win11_debloat_detected_system_state, build_win11_debloat_registry_preview,
    default_win11_debloat_profile, import_win11_debloat_config_categories,
    parse_win11_debloat_config_profile, search_win11_debloat_app_indices,
    selected_win11_debloat_app_ids_for_removal, serialize_win11_debloat_config_categories,
    set_win11_debloat_feature, summarize_win11_debloat_config_categories,
    summarize_win11_debloat_profile_categories, Win11DebloatApp, Win11DebloatCatalogProvider,
    Win11DebloatConfigCategory, Win11DebloatConfigCategorySummary, Win11DebloatProfile,
    Win11DebloatResources, MAX_WIN11_DEBLOAT_CONFIG_BYTES,
};
use app_core::win11_debloat_regfile::{
    Win11DebloatRegistryOperationKind, Win11DebloatRegistryValue,
};
use app_core::win11_debloat_state::{
    Win11DebloatSystemFeatureState, Win11DebloatSystemStateContext,
};
use eframe::egui;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
#[path = "win11_debloat_edge.rs"]
mod win11_debloat_edge;
#[cfg(windows)]
#[path = "win11_debloat_inventory.rs"]
mod win11_debloat_inventory;
#[cfg(windows)]
#[path = "win11_debloat_optional_feature.rs"]
mod win11_debloat_optional_feature;
#[cfg(windows)]
#[path = "win11_debloat_protection.rs"]
mod win11_debloat_protection;
#[cfg(windows)]
#[path = "win11_debloat_removal.rs"]
mod win11_debloat_removal;
#[cfg(windows)]
#[path = "win11_debloat_start_menu.rs"]
mod win11_debloat_start_menu;
#[cfg(windows)]
#[path = "win11_debloat_store.rs"]
mod win11_debloat_store;
#[cfg(windows)]
#[path = "win11_debloat_widgets.rs"]
mod win11_debloat_widgets;

type ImportFileResult = Result<(String, Vec<Win11DebloatConfigCategorySummary>), String>;

#[cfg(windows)]
#[derive(Default)]
struct RegistryProtection {
    backup_running: bool,
    listing_running: bool,
    listing_loaded: bool,
    backup_entries: Vec<app_platform_windows::Win11DebloatBackupListEntry>,
    current_apply_backup: Option<PathBuf>,
    inspection_running: bool,
    inspection: Option<(
        PathBuf,
        app_core::win11_debloat_backup::Win11DebloatRegistryBackup,
    )>,
    delete_target: Option<PathBuf>,
    delete_confirmed: bool,
    delete_confirmation: String,
    delete_running: bool,
    apply_confirmed: bool,
    apply_confirmation: String,
    apply_running: bool,
    restore_preview_running: bool,
    restore_preview: Option<app_platform_windows::Win11DebloatRegistryRestoreDiff>,
    restore_confirmed: bool,
    restore_confirmation: String,
    restore_running: bool,
}

#[cfg(windows)]
impl RegistryProtection {
    fn busy(&self) -> bool {
        self.backup_running
            || self.listing_running
            || self.inspection_running
            || self.delete_running
            || self.apply_running
            || self.restore_preview_running
            || self.restore_running
    }
}

enum WorkerMessage {
    Loaded(Result<(Win11DebloatResources, Win11DebloatProfile), String>),
    SystemState(Result<app_core::win11_debloat::Win11DebloatSystemStateSnapshot, String>),
    Preview(Result<Vec<app_core::win11_debloat::Win11DebloatPlannedRegistryOperation>, String>),
    #[cfg(windows)]
    BackupCreated(Result<(PathBuf, usize), String>),
    #[cfg(windows)]
    BackupList(Result<Vec<app_platform_windows::Win11DebloatBackupListEntry>, String>),
    #[cfg(windows)]
    BackupInspected(
        Result<
            (
                PathBuf,
                app_core::win11_debloat_backup::Win11DebloatRegistryBackup,
            ),
            String,
        >,
    ),
    #[cfg(windows)]
    BackupDeleted(Result<PathBuf, String>),
    #[cfg(windows)]
    RegistryApplied(Result<RegistryApplySummary, String>),
    #[cfg(windows)]
    RestorePreview(Result<app_platform_windows::Win11DebloatRegistryRestoreDiff, String>),
    #[cfg(windows)]
    RegistryRestored(Result<app_platform_windows::Win11DebloatRegistryRestoreOutcome, String>),
    #[cfg(windows)]
    AppsRemoved(Vec<app_core::win11_debloat::Win11DebloatAppRemovalResult>),
    #[cfg(windows)]
    InstalledApps(Result<(BTreeSet<usize>, Option<String>), String>),
    #[cfg(windows)]
    StoreState(Result<Option<PathBuf>, String>),
    #[cfg(windows)]
    StoreAction(Result<win11_debloat_store::StoreActionOutcome, String>),
    #[cfg(windows)]
    WidgetsRemoved(Result<Vec<app_core::win11_debloat::Win11DebloatAppRemovalResult>, String>),
    #[cfg(windows)]
    OptionalFeature(Result<app_integration::Win11DebloatOptionalFeatureResult, String>),
    #[cfg(windows)]
    EdgeRemoved(Result<String, String>),
    #[cfg(windows)]
    StartMenuApplied(Result<Vec<app_platform_windows::Win11DebloatStartMenuItemResult>, String>),
    ImportFile(ImportFileResult),
    Imported(Result<Win11DebloatProfile, String>),
    Saved(Result<PathBuf, String>),
    Exported(Result<PathBuf, String>),
}

#[cfg(windows)]
struct RegistryApplySummary {
    operation_count: usize,
    restore_point_created: bool,
    telemetry_selected: bool,
    explorer_restart_error: Option<String>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Section {
    Tweaks,
    Applications,
    Deployment,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum TransferMode {
    Import,
    Export,
}

struct TransferDialog {
    mode: TransferMode,
    summaries: Vec<Win11DebloatConfigCategorySummary>,
    selected: Vec<bool>,
    import_json: Option<String>,
}

pub(super) struct Win11DebloatPanel {
    provider: Arc<dyn Win11DebloatCatalogProvider>,
    sender: mpsc::Sender<WorkerMessage>,
    receiver: mpsc::Receiver<WorkerMessage>,
    resources: Option<Win11DebloatResources>,
    profile: Option<Win11DebloatProfile>,
    section: Section,
    feature_search: String,
    app_search: String,
    load_attempted: bool,
    loading: bool,
    state_loading: bool,
    previewing: bool,
    transferring: bool,
    preview: Option<Vec<app_core::win11_debloat::Win11DebloatPlannedRegistryOperation>>,
    state_snapshot: Option<app_core::win11_debloat::Win11DebloatSystemStateSnapshot>,
    transfer_dialog: Option<TransferDialog>,
    #[cfg(windows)]
    registry_protection: RegistryProtection,
    #[cfg(windows)]
    app_removal: win11_debloat_removal::AppRemoval,
    #[cfg(windows)]
    installed_apps: win11_debloat_inventory::InstalledAppsFilter,
    #[cfg(windows)]
    store_workflow: win11_debloat_store::StoreWorkflow,
    #[cfg(windows)]
    widgets_removal: win11_debloat_widgets::WidgetsRemoval,
    #[cfg(windows)]
    optional_feature: win11_debloat_optional_feature::OptionalFeatureWorkflow,
    #[cfg(windows)]
    edge_removal: win11_debloat_edge::EdgeRemoval,
    #[cfg(windows)]
    start_menu: win11_debloat_start_menu::StartMenuWorkflow,
    history_events: Vec<(String, String, String)>,
    error: Option<String>,
    notice: Option<String>,
}

impl Win11DebloatPanel {
    pub(super) fn new(provider: Arc<dyn Win11DebloatCatalogProvider>) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            provider,
            sender,
            receiver,
            resources: None,
            profile: None,
            section: Section::Tweaks,
            feature_search: String::new(),
            app_search: String::new(),
            load_attempted: false,
            loading: false,
            state_loading: false,
            previewing: false,
            transferring: false,
            preview: None,
            state_snapshot: None,
            transfer_dialog: None,
            #[cfg(windows)]
            registry_protection: RegistryProtection::default(),
            #[cfg(windows)]
            app_removal: win11_debloat_removal::AppRemoval::default(),
            #[cfg(windows)]
            installed_apps: win11_debloat_inventory::InstalledAppsFilter::default(),
            #[cfg(windows)]
            store_workflow: win11_debloat_store::StoreWorkflow::default(),
            #[cfg(windows)]
            widgets_removal: win11_debloat_widgets::WidgetsRemoval::default(),
            #[cfg(windows)]
            optional_feature: win11_debloat_optional_feature::OptionalFeatureWorkflow::default(),
            #[cfg(windows)]
            edge_removal: win11_debloat_edge::EdgeRemoval::default(),
            #[cfg(windows)]
            start_menu: win11_debloat_start_menu::StartMenuWorkflow::default(),
            history_events: Vec::new(),
            error: None,
            notice: None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.loading || self.state_loading || self.previewing || self.transferring || {
            #[cfg(windows)]
            {
                self.registry_protection.busy()
                    || self.app_removal.running
                    || self.installed_apps.running
                    || self.store_workflow.state_loading
                    || self.store_workflow.action_running
                    || self.widgets_removal.running
                    || self.optional_feature.running
                    || self.edge_removal.running
                    || self.start_menu.running
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    fn invalidate_preview(&mut self) {
        self.preview = None;
        #[cfg(windows)]
        {
            self.registry_protection.current_apply_backup = None;
            self.registry_protection.apply_confirmed = false;
            self.registry_protection.apply_confirmation.clear();
        }
    }

    #[cfg(windows)]
    fn invalidate_app_removal(&mut self) {
        self.app_removal.confirmed = false;
        self.app_removal.confirmation.clear();
        self.app_removal.results = None;
        self.invalidate_edge_removal();
        self.invalidate_start_menu();
    }

    #[cfg(windows)]
    fn invalidate_store_confirmation(&mut self) {
        self.store_workflow.apply_confirmed = false;
        self.store_workflow.apply_confirmation.clear();
        self.store_workflow.restore_confirmed = false;
        self.store_workflow.restore_confirmation.clear();
    }

    #[cfg(windows)]
    fn invalidate_widgets_removal(&mut self) {
        self.widgets_removal.confirmed = false;
        self.widgets_removal.confirmation.clear();
        self.widgets_removal.results = None;
    }

    #[cfg(windows)]
    fn invalidate_optional_feature(&mut self) {
        self.optional_feature.confirmed = false;
        self.optional_feature.confirmation.clear();
        self.optional_feature.result = None;
    }

    #[cfg(windows)]
    fn invalidate_edge_removal(&mut self) {
        self.edge_removal.confirmed = false;
        self.edge_removal.confirmation.clear();
        self.edge_removal.result = None;
    }

    #[cfg(windows)]
    fn invalidate_start_menu(&mut self) {
        self.start_menu.confirmed = false;
        self.start_menu.confirmation.clear();
        self.start_menu.results = None;
        self.start_menu.error = None;
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if self.resources.is_none() && !self.loading {
            self.start_load();
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                WorkerMessage::Loaded(result) => {
                    self.loading = false;
                    match result {
                        Ok((resources, profile)) => {
                            self.resources = Some(resources);
                            self.profile = Some(profile);
                            self.invalidate_preview();
                            #[cfg(windows)]
                            self.invalidate_app_removal();
                            #[cfg(windows)]
                            self.invalidate_store_confirmation();
                            #[cfg(windows)]
                            self.invalidate_widgets_removal();
                            #[cfg(windows)]
                            self.invalidate_optional_feature();
                            self.error = None;
                            self.notice = Some(
                                crate::language::text(language, "win11_core_notice_loaded")
                                    .to_owned(),
                            );
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                WorkerMessage::SystemState(result) => {
                    self.state_loading = false;
                    match result {
                        Ok(snapshot) => {
                            self.state_snapshot = Some(snapshot);
                            self.notice = Some(
                                crate::language::text(language, "win11_core_notice_state_read")
                                    .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                WorkerMessage::Preview(result) => {
                    self.previewing = false;
                    match result {
                        Ok(preview) => {
                            self.preview = Some(preview);
                            self.notice = Some(
                                crate::language::text(language, "win11_core_notice_preview")
                                    .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                #[cfg(windows)]
                WorkerMessage::BackupCreated(result) => {
                    self.registry_protection.backup_running = false;
                    match result {
                        Ok((path, feature_count)) => {
                            self.registry_protection.current_apply_backup = Some(path.clone());
                            self.registry_protection.apply_confirmed = false;
                            self.registry_protection.apply_confirmation.clear();
                            self.notice = Some(crate::language::text_with_values(
                                language,
                                "win11_protect_backup_created",
                                &[("count", feature_count.to_string())],
                            ));
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_backup")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_history_create")
                                    .to_owned(),
                                crate::language::text_with_values(
                                    language,
                                    "win11_protect_backup_saved_history",
                                    &[("count", feature_count.to_string())],
                                ),
                            ));
                            win11_debloat_protection::start_backup_listing(self, language);
                        }
                        Err(error) => {
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_backup")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_history_create")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_failure_history")
                                    .to_owned(),
                            ));
                            self.error = Some(error);
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::BackupList(result) => {
                    self.registry_protection.listing_running = false;
                    self.registry_protection.listing_loaded = true;
                    match result {
                        Ok(entries) => {
                            self.registry_protection.backup_entries = entries;
                            self.notice = Some(
                                crate::language::text(
                                    language,
                                    "win11_protect_backup_list_refreshed",
                                )
                                .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                #[cfg(windows)]
                WorkerMessage::BackupInspected(result) => {
                    self.registry_protection.inspection_running = false;
                    match result {
                        Ok(inspection) => {
                            self.registry_protection.inspection = Some(inspection);
                            self.registry_protection.restore_preview = None;
                            self.registry_protection.restore_confirmed = false;
                            self.registry_protection.restore_confirmation.clear();
                            self.notice = Some(
                                crate::language::text(language, "win11_protect_inspected_notice")
                                    .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                #[cfg(windows)]
                WorkerMessage::BackupDeleted(result) => {
                    self.registry_protection.delete_running = false;
                    match result {
                        Ok(path) => {
                            self.registry_protection
                                .backup_entries
                                .retain(|entry| entry.path != path);
                            if self.registry_protection.current_apply_backup.as_ref() == Some(&path)
                            {
                                self.registry_protection.current_apply_backup = None;
                                self.registry_protection.apply_confirmed = false;
                                self.registry_protection.apply_confirmation.clear();
                            }
                            if self
                                .registry_protection
                                .inspection
                                .as_ref()
                                .is_some_and(|(inspected_path, _)| inspected_path == &path)
                            {
                                self.registry_protection.inspection = None;
                                self.registry_protection.restore_preview = None;
                                self.registry_protection.restore_confirmed = false;
                                self.registry_protection.restore_confirmation.clear();
                            }
                            self.registry_protection.delete_target = None;
                            self.registry_protection.delete_confirmed = false;
                            self.registry_protection.delete_confirmation.clear();
                            self.notice = Some(
                                crate::language::text(language, "win11_protect_deleted_notice")
                                    .to_owned(),
                            );
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_backup")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_history_delete")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_deleted_history")
                                    .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_backup")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_history_delete")
                                    .to_owned(),
                                crate::language::text(language, "win11_protect_failure_history")
                                    .to_owned(),
                            ));
                            self.error = Some(error);
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::RegistryApplied(result) => {
                    self.registry_protection.apply_running = false;
                    self.state_snapshot = None;
                    match result {
                        Ok(summary) => {
                            let explorer_restart_failed = summary.explorer_restart_error.is_some();
                            self.preview = None;
                            self.state_snapshot = None;
                            self.registry_protection.current_apply_backup = None;
                            self.registry_protection.apply_confirmed = false;
                            self.registry_protection.apply_confirmation.clear();
                            let mut message = if summary.operation_count == 0 {
                                crate::language::text(
                                    language,
                                    "win11_protect_restore_point_created",
                                )
                                .to_owned()
                            } else if summary.telemetry_selected {
                                crate::language::text_with_values(
                                    language,
                                    "win11_protect_apply_success_telemetry",
                                    &[("count", summary.operation_count.to_string())],
                                )
                            } else {
                                crate::language::text_with_values(
                                    language,
                                    "win11_protect_apply_success",
                                    &[("count", summary.operation_count.to_string())],
                                )
                            };
                            if let Some(error) = summary.explorer_restart_error {
                                message.push_str(&crate::language::text_with_values(
                                    language,
                                    "win11_protect_explorer_failed",
                                    &[("error", error)],
                                ));
                                self.error = Some(message);
                                self.notice = None;
                            } else {
                                if summary.restore_point_created {
                                    message.push_str(crate::language::text(
                                        language,
                                        "win11_protect_restore_point_suffix",
                                    ));
                                }
                                self.notice = Some(message);
                                self.error = None;
                            }
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_apply")
                                    .to_owned(),
                                crate::language::text(
                                    language,
                                    "win11_protect_history_apply_action",
                                )
                                .to_owned(),
                                if explorer_restart_failed {
                                    crate::language::text(
                                        language,
                                        "win11_protect_apply_history_explorer_failed",
                                    )
                                    .to_owned()
                                } else {
                                    crate::language::text(
                                        language,
                                        "win11_protect_completed_history",
                                    )
                                    .to_owned()
                                },
                            ));
                        }
                        Err(error) => {
                            self.preview = None;
                            self.registry_protection.apply_confirmed = false;
                            self.registry_protection.apply_confirmation.clear();
                            self.error = Some(crate::language::text_with_values(
                                language,
                                "win11_protect_apply_failure_caution",
                                &[("error", error)],
                            ));
                            self.notice = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_apply")
                                    .to_owned(),
                                crate::language::text(
                                    language,
                                    "win11_protect_history_apply_action",
                                )
                                .to_owned(),
                                crate::language::text(language, "win11_protect_failure_history")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::RestorePreview(result) => {
                    self.registry_protection.restore_preview_running = false;
                    match result {
                        Ok(diff) => {
                            self.registry_protection.restore_preview = Some(diff);
                            self.notice = Some(
                                crate::language::text(
                                    language,
                                    "win11_protect_restore_preview_ready",
                                )
                                .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => {
                            self.registry_protection.restore_preview = None;
                            self.error = Some(error);
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::RegistryRestored(result) => {
                    self.registry_protection.restore_running = false;
                    self.state_snapshot = None;
                    match result {
                        Ok(outcome) => {
                            self.preview = None;
                            self.state_snapshot = None;
                            self.registry_protection.current_apply_backup = None;
                            self.registry_protection.restore_preview = None;
                            self.registry_protection.restore_confirmed = false;
                            self.registry_protection.restore_confirmation.clear();
                            self.notice = Some(win11_debloat_protection::describe_restore_outcome(
                                &outcome, language,
                            ));
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_restore")
                                    .to_owned(),
                                crate::language::text(
                                    language,
                                    "win11_protect_history_restore_action",
                                )
                                .to_owned(),
                                crate::language::text(language, "win11_protect_completed_history")
                                    .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.registry_protection.restore_preview = None;
                            self.registry_protection.restore_confirmed = false;
                            self.registry_protection.restore_confirmation.clear();
                            self.error = Some(crate::language::text_with_values(
                                language,
                                "win11_protect_restore_failure_caution",
                                &[("error", error)],
                            ));
                            self.notice = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_protect_history_restore")
                                    .to_owned(),
                                crate::language::text(
                                    language,
                                    "win11_protect_history_restore_action",
                                )
                                .to_owned(),
                                crate::language::text(language, "win11_protect_failure_history")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::AppsRemoved(results) => {
                    self.app_removal.running = false;
                    self.app_removal.cancellation = None;
                    self.state_snapshot = None;
                    self.invalidate_edge_removal();
                    let removed = results
                        .iter()
                        .filter(|result| {
                            result.status
                                == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Removed
                        })
                        .count();
                    let absent = results
                        .iter()
                        .filter(|result| {
                            result.status
                                == app_core::win11_debloat::Win11DebloatAppRemovalStatus::AlreadyAbsent
                        })
                        .count();
                    let failed = results
                        .iter()
                        .filter(|result| {
                            result.status
                                == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Failed
                        })
                        .count();
                    let cancelled = results
                        .iter()
                        .filter(|result| {
                            result.status
                                == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Cancelled
                        })
                        .count();
                    self.app_removal.results = Some(results);
                    self.app_removal.confirmed = false;
                    self.app_removal.confirmation.clear();
                    self.preview = None;
                    self.notice = Some(crate::language::text_with_values(
                        language,
                        "win11_remove_notice_finished",
                        &[
                            ("removed", removed.to_string()),
                            ("absent", absent.to_string()),
                            ("failed", failed.to_string()),
                            ("cancelled", cancelled.to_string()),
                        ],
                    ));
                    self.error = None;
                    self.history_events.push((
                        crate::language::text(language, "win11_remove_history_title").to_owned(),
                        crate::language::text(language, "win11_remove_history_action").to_owned(),
                        crate::language::text_with_values(
                            language,
                            "win11_remove_history_summary",
                            &[
                                (
                                    "count",
                                    self.app_removal
                                        .results
                                        .as_ref()
                                        .map_or(0, Vec::len)
                                        .to_string(),
                                ),
                                ("removed", removed.to_string()),
                                ("absent", absent.to_string()),
                                ("failed", failed.to_string()),
                                ("cancelled", cancelled.to_string()),
                            ],
                        ),
                    ));
                }
                #[cfg(windows)]
                WorkerMessage::InstalledApps(result) => {
                    self.installed_apps.running = false;
                    match result {
                        Ok((indices, warning)) => {
                            self.installed_apps.indices = Some(indices);
                            self.installed_apps.warning = warning;
                            self.installed_apps.error = None;
                        }
                        Err(error) => {
                            self.installed_apps.enabled = false;
                            self.installed_apps.indices = None;
                            self.installed_apps.error = Some(
                                crate::language::text(language, "win11_inventory_error")
                                    .replace("{error}", &error),
                            );
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::WidgetsRemoved(result) => {
                    self.widgets_removal.running = false;
                    self.widgets_removal.cancellation = None;
                    self.state_snapshot = None;
                    match result {
                        Ok(results) => {
                            let removed = results
                                .iter()
                                .filter(|result| {
                                    result.status
                                        == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Removed
                                })
                                .count();
                            let absent = results
                                .iter()
                                .filter(|result| {
                                    result.status
                                        == app_core::win11_debloat::Win11DebloatAppRemovalStatus::AlreadyAbsent
                                })
                                .count();
                            let failed = results
                                .iter()
                                .filter(|result| {
                                    result.status
                                        == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Failed
                                })
                                .count();
                            let cancelled = results
                                .iter()
                                .filter(|result| {
                                    result.status
                                        == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Cancelled
                                })
                                .count();
                            self.widgets_removal.results = Some(results);
                            self.notice = Some(crate::language::text_with_values(
                                language,
                                "win11_widgets_notice_finished",
                                &[
                                    ("removed", removed.to_string()),
                                    ("absent", absent.to_string()),
                                    ("failed", failed.to_string()),
                                    ("cancelled", cancelled.to_string()),
                                ],
                            ));
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_widgets_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_widgets_history_action")
                                    .to_owned(),
                                crate::language::text_with_values(
                                    language,
                                    "win11_widgets_history_summary",
                                    &[
                                        (
                                            "count",
                                            self.widgets_removal
                                                .results
                                                .as_ref()
                                                .map_or(0, Vec::len)
                                                .to_string(),
                                        ),
                                        ("removed", removed.to_string()),
                                        ("absent", absent.to_string()),
                                        ("failed", failed.to_string()),
                                        ("cancelled", cancelled.to_string()),
                                    ],
                                ),
                            ));
                        }
                        Err(error) => {
                            self.widgets_removal.results = None;
                            self.notice = None;
                            self.error = Some(error);
                            self.history_events.push((
                                crate::language::text(language, "win11_widgets_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_widgets_history_action")
                                    .to_owned(),
                                crate::language::text(language, "win11_widgets_history_failed")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::OptionalFeature(result) => {
                    self.optional_feature.running = false;
                    self.state_snapshot = None;
                    self.invalidate_optional_feature();
                    match result {
                        Ok(result) => {
                            let succeeded =
                                result.steps.iter().filter(|step| step.succeeded).count();
                            let failed = result.steps.iter().filter(|step| !step.succeeded).count();
                            let cancelled = result.cancelled;
                            let feature = win11_debloat_optional_feature::feature_label(
                                language,
                                &result.feature_id,
                            )
                            .to_owned();
                            let mut notice = if result.succeeded() {
                                crate::language::text_with_values(
                                    language,
                                    "win11_optional_success_notice",
                                    &[
                                        ("feature", feature.clone()),
                                        ("count", succeeded.to_string()),
                                    ],
                                )
                            } else if cancelled {
                                crate::language::text_with_values(
                                    language,
                                    "win11_optional_partial_cancelled_notice",
                                    &[
                                        ("feature", feature.clone()),
                                        ("succeeded", succeeded.to_string()),
                                        ("failed", failed.to_string()),
                                    ],
                                )
                            } else {
                                crate::language::text_with_values(
                                    language,
                                    "win11_optional_partial_notice",
                                    &[
                                        ("feature", feature.clone()),
                                        ("succeeded", succeeded.to_string()),
                                        ("failed", failed.to_string()),
                                    ],
                                )
                            };
                            if result.succeeded()
                                && result.steps.iter().any(|step| step.reboot_required)
                            {
                                notice.push_str(crate::language::text(
                                    language,
                                    "win11_optional_reboot_suffix",
                                ));
                            }
                            self.notice = Some(notice);
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_optional_history_title")
                                    .to_owned(),
                                crate::language::text_with_values(
                                    language,
                                    "win11_optional_history_action",
                                    &[
                                        (
                                            "action",
                                            crate::language::text(
                                                language,
                                                if result.enabling {
                                                    "win11_optional_action_enable"
                                                } else {
                                                    "win11_optional_action_disable"
                                                },
                                            )
                                            .to_owned(),
                                        ),
                                        ("feature", feature),
                                    ],
                                ),
                                crate::language::text_with_values(
                                    language,
                                    "win11_optional_history_summary",
                                    &[
                                        ("total", result.steps.len().to_string()),
                                        ("expected", result.expected_steps.to_string()),
                                        ("succeeded", succeeded.to_string()),
                                        ("failed", failed.to_string()),
                                        (
                                            "cancelled",
                                            crate::language::text(
                                                language,
                                                if cancelled {
                                                    "win11_optional_yes"
                                                } else {
                                                    "win11_optional_no"
                                                },
                                            )
                                            .to_owned(),
                                        ),
                                    ],
                                ),
                            ));
                            self.optional_feature.result = Some(result);
                        }
                        Err(error) => {
                            self.notice = None;
                            self.error = Some(error);
                            self.history_events.push((
                                crate::language::text(language, "win11_optional_history_title")
                                    .to_owned(),
                                crate::language::text(
                                    language,
                                    "win11_optional_history_error_action",
                                )
                                .to_owned(),
                                crate::language::text(language, "win11_optional_history_error")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::EdgeRemoved(result) => {
                    self.edge_removal.running = false;
                    match result {
                        Ok(message) => {
                            if message.starts_with("Edge 强制卸载完成") {
                                win11_debloat_edge::apply_force_removal_to_pending_results(
                                    self, language,
                                );
                            }
                            self.edge_removal.result = Some(message.clone());
                            self.notice = Some(message);
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_edge_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_edge_history_action")
                                    .to_owned(),
                                crate::language::text(language, "win11_edge_history_success")
                                    .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.edge_removal.result = None;
                            self.notice = None;
                            self.error = Some(error);
                            self.history_events.push((
                                crate::language::text(language, "win11_edge_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_edge_history_action")
                                    .to_owned(),
                                crate::language::text(language, "win11_edge_history_failed")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::StartMenuApplied(result) => {
                    self.start_menu.running = false;
                    self.state_snapshot = None;
                    self.start_menu.confirmed = false;
                    self.start_menu.confirmation.clear();
                    match result {
                        Ok(results) => {
                            let succeeded =
                                results.iter().filter(|result| result.succeeded).count();
                            let failed = results.len().saturating_sub(succeeded);
                            self.start_menu.results = Some(
                                results
                                    .iter()
                                    .enumerate()
                                    .map(|(index, result)| {
                                        win11_debloat_start_menu::ProfileOutcome {
                                            number: index + 1,
                                            succeeded: result.succeeded,
                                            backup_created: result.backup.is_some(),
                                        }
                                    })
                                    .collect(),
                            );
                            let summary = crate::language::text_with_values(
                                language,
                                "win11_start_notice_finished",
                                &[
                                    ("succeeded", succeeded.to_string()),
                                    ("failed", failed.to_string()),
                                ],
                            );
                            if failed == 0 {
                                self.start_menu.error = None;
                                self.notice = Some(summary.clone());
                                self.error = None;
                            } else {
                                self.start_menu.error = Some(
                                    crate::language::text(language, "win11_start_partial_failure")
                                        .to_owned(),
                                );
                                self.notice = None;
                                self.error = Some(summary.clone());
                            }
                            self.history_events.push((
                                crate::language::text(language, "win11_start_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_start_history_action")
                                    .to_owned(),
                                summary,
                            ));
                        }
                        Err(error) => {
                            self.start_menu.results = None;
                            self.start_menu.error = Some(error);
                            self.notice = None;
                            self.error = Some(
                                crate::language::text(language, "win11_start_error_failed")
                                    .to_owned(),
                            );
                            self.history_events.push((
                                crate::language::text(language, "win11_start_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_start_history_action")
                                    .to_owned(),
                                crate::language::text(language, "win11_start_history_failed")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::StoreState(result) => {
                    self.store_workflow.state_loading = false;
                    match result {
                        Ok(path) => {
                            self.store_workflow.state_loaded = true;
                            self.store_workflow.state_path = path;
                            self.store_workflow.state_error = None;
                        }
                        Err(error) => {
                            self.store_workflow.state_loaded = false;
                            self.store_workflow.state_path = None;
                            self.store_workflow.state_error = Some(error);
                        }
                    }
                }
                #[cfg(windows)]
                WorkerMessage::StoreAction(result) => {
                    self.store_workflow.action_running = false;
                    self.invalidate_store_confirmation();
                    match result {
                        Ok(win11_debloat_store::StoreActionOutcome::Applied) => {
                            let message =
                                crate::language::text(language, "win11_store_applied_notice")
                                    .to_owned();
                            self.store_workflow.last_action = Some(message.clone());
                            self.notice = Some(message);
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_store_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_apply")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_applied")
                                    .to_owned(),
                            ));
                        }
                        Ok(win11_debloat_store::StoreActionOutcome::Restored) => {
                            let message =
                                crate::language::text(language, "win11_store_restored_notice")
                                    .to_owned();
                            self.store_workflow.last_action = Some(message.clone());
                            self.notice = Some(message);
                            self.error = None;
                            self.history_events.push((
                                crate::language::text(language, "win11_store_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_restore")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_restored")
                                    .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.store_workflow.last_action = None;
                            self.notice = None;
                            self.error = Some(error);
                            self.history_events.push((
                                crate::language::text(language, "win11_store_history_title")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_action")
                                    .to_owned(),
                                crate::language::text(language, "win11_store_history_failed")
                                    .to_owned(),
                            ));
                        }
                    }
                    win11_debloat_store::refresh_state(self, language);
                }
                WorkerMessage::ImportFile(result) => {
                    self.transferring = false;
                    match result {
                        Ok((json, summaries)) => {
                            let selected =
                                summaries.iter().map(|summary| summary.enabled).collect();
                            self.transfer_dialog = Some(TransferDialog {
                                mode: TransferMode::Import,
                                summaries,
                                selected,
                                import_json: Some(json),
                            });
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                WorkerMessage::Imported(result) => {
                    self.transferring = false;
                    match result {
                        Ok(profile) => {
                            self.profile = Some(profile);
                            self.invalidate_preview();
                            #[cfg(windows)]
                            self.invalidate_app_removal();
                            #[cfg(windows)]
                            self.invalidate_store_confirmation();
                            #[cfg(windows)]
                            self.invalidate_widgets_removal();
                            #[cfg(windows)]
                            self.invalidate_optional_feature();
                            self.notice = Some(
                                crate::language::text(language, "win11_transfer_imported_notice")
                                    .to_owned(),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                WorkerMessage::Saved(result) => {
                    self.transferring = false;
                    match result {
                        Ok(path) => {
                            self.notice = Some(
                                crate::language::text(language, "win11_transfer_saved_notice")
                                    .replace("{path}", &path.display().to_string()),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                WorkerMessage::Exported(result) => {
                    self.transferring = false;
                    match result {
                        Ok(path) => {
                            self.notice = Some(
                                crate::language::text(language, "win11_transfer_exported_notice")
                                    .replace("{path}", &path.display().to_string()),
                            );
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
        if self.busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.load_attempted && !self.loading {
            self.start_load();
        }
        egui::ScrollArea::vertical()
            .id_salt("unified_win11_debloat_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    self.render_page(ui, other_operations_busy, language)
                });
            });
        self.show_transfer_dialog(ui.ctx(), language);
    }

    fn render_page(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.heading(crate::language::text(language, "win11_core_title"));
        ui.label(crate::language::text(language, "win11_core_description"));
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(app_material::success(), notice);
        }
        if self.loading {
            crate::loading(ui, crate::language::text(language, "win11_core_loading"));
            return;
        }
        let Some(resources) = self.resources.as_ref() else {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "win11_core_catalog_missing"),
            );
            if ui
                .button(crate::language::text(language, "win11_core_retry"))
                .clicked()
            {
                self.start_load();
            }
            return;
        };
        if self.profile.is_none() {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, "win11_core_profile_missing"),
            );
            return;
        }
        ui.label(
            crate::language::text(language, "win11_core_catalog_summary")
                .replace("{version}", &resources.catalog.version)
                .replace("{settings}", &resources.catalog.features.len().to_string())
                .replace("{applications}", &resources.apps.apps.len().to_string())
                .replace("{groups}", &resources.catalog.ui_groups.len().to_string())
                .replace("{presets}", &resources.apps.presets.len().to_string()),
        );
        self.render_actions(ui, other_operations_busy, language);
        self.render_system_state_controls(ui, other_operations_busy, language);
        ui.separator();
        #[cfg(windows)]
        let section_navigation_enabled = !self.busy();
        #[cfg(not(windows))]
        let section_navigation_enabled = true;
        ui.add_enabled_ui(section_navigation_enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (section, label) in [
                    (
                        Section::Tweaks,
                        crate::language::text(language, "win11_core_section_tweaks"),
                    ),
                    (
                        Section::Applications,
                        crate::language::text(language, "win11_core_section_apps"),
                    ),
                    (
                        Section::Deployment,
                        crate::language::text(language, "win11_core_section_deployment"),
                    ),
                ] {
                    ui.selectable_value(&mut self.section, section, label);
                }
            });
        });
        ui.separator();
        ui.add_enabled_ui(
            !self.transferring && !self.previewing && !other_operations_busy,
            |ui| match self.section {
                Section::Tweaks => self.render_tweaks(ui, language),
                Section::Applications => self.render_apps(ui, other_operations_busy, language),
                Section::Deployment => self.render_deployment(ui, language),
            },
        );
        self.render_preview(ui, language);
        #[cfg(windows)]
        self.render_protected_registry_controls(ui, other_operations_busy, language);
    }

    fn render_actions(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "win11_core_restore_defaults",
                    )),
                )
                .clicked()
            {
                if let Some(resources) = &self.resources {
                    self.profile = Some(default_win11_debloat_profile(
                        &resources.catalog,
                        &resources.apps,
                        &resources.defaults,
                    ));
                    self.invalidate_preview();
                    #[cfg(windows)]
                    self.invalidate_app_removal();
                    #[cfg(windows)]
                    self.invalidate_store_confirmation();
                    #[cfg(windows)]
                    self.invalidate_widgets_removal();
                    #[cfg(windows)]
                    self.invalidate_optional_feature();
                    self.notice = Some(
                        crate::language::text(language, "win11_core_notice_defaults").to_owned(),
                    );
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(language, "win11_core_save")),
                )
                .clicked()
            {
                self.start_save();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(language, "win11_core_import")),
                )
                .clicked()
            {
                self.begin_import(language);
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(language, "win11_core_export")),
                )
                .clicked()
            {
                self.begin_export();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(language, "win11_core_build_preview")),
                )
                .clicked()
            {
                self.start_preview();
            }
            if self.previewing {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    "win11_core_building_preview",
                ));
            }
            if self.transferring {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    "win11_core_processing_config",
                ));
            }
        });
        ui.label(crate::language::text(
            language,
            "win11_core_profile_files_only",
        ));
    }

    fn render_system_state_controls(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let snapshot = self.state_snapshot.clone();
        let rows = match (&self.resources, &self.profile, &snapshot) {
            (Some(resources), Some(profile), Some(snapshot)) => resources
                .catalog
                .features
                .iter()
                .filter_map(|feature| {
                    let state = system_state_for_feature(snapshot, &feature.id)?.clone();
                    let selected = profile.feature_states.get(&feature.id).copied();
                    Some((feature.label.clone(), state, selected))
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let (applied_count, not_applied_count, unknown_count) = snapshot
            .as_ref()
            .map(|snapshot| {
                let states = snapshot
                    .registry_feature_states
                    .values()
                    .chain(snapshot.special_feature_states.values());
                states.fold((0usize, 0usize, 0usize), |mut counts, state| {
                    match state {
                        Win11DebloatSystemFeatureState::Applied => counts.0 += 1,
                        Win11DebloatSystemFeatureState::NotApplied => counts.1 += 1,
                        Win11DebloatSystemFeatureState::Unknown(_) => counts.2 += 1,
                    }
                    counts
                })
            })
            .unwrap_or_default();

        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(crate::language::text(language, "win11_core_read_state")),
                    )
                    .clicked()
                {
                    self.start_system_state_read(language);
                }
                if self.state_loading {
                    ui.spinner();
                    ui.label(crate::language::text(language, "win11_core_reading_state"));
                }
                if snapshot.is_some()
                    && ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "win11_core_use_known_states",
                            )),
                        )
                        .clicked()
                {
                    self.use_detected_system_state_for_draft(language);
                }
            });
            if snapshot.is_some() {
                ui.label(
                    crate::language::text(language, "win11_core_state_counts")
                        .replace("{applied}", &applied_count.to_string())
                        .replace("{not_applied}", &not_applied_count.to_string())
                        .replace("{unknown}", &unknown_count.to_string()),
                );
                if unknown_count > 0 {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_core_unknown_preserved"),
                    );
                }
                egui::CollapsingHeader::new(
                    crate::language::text(language, "win11_core_state_entries")
                        .replace("{count}", &rows.len().to_string()),
                )
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("win11_debloat_system_state_rows")
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for (label, state, selected) in &rows {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(label);
                                    match state {
                                        Win11DebloatSystemFeatureState::Applied => {
                                            ui.colored_label(
                                                app_material::success(),
                                                crate::language::text(
                                                    language,
                                                    "win11_core_state_applied",
                                                ),
                                            );
                                        }
                                        Win11DebloatSystemFeatureState::NotApplied => {
                                            ui.label(crate::language::text(
                                                language,
                                                "win11_core_state_not_applied",
                                            ));
                                        }
                                        Win11DebloatSystemFeatureState::Unknown(error) => {
                                            ui.colored_label(
                                                app_material::warning(),
                                                crate::language::text(
                                                    language,
                                                    "win11_core_state_unknown",
                                                ),
                                            )
                                            .on_hover_text(error);
                                        }
                                    }
                                    if let (Some(selected), Some(detected)) =
                                        (selected, state.applied())
                                    {
                                        if selected != &detected {
                                            ui.colored_label(
                                                app_material::warning(),
                                                crate::language::text(
                                                    language,
                                                    "win11_core_draft_differs",
                                                ),
                                            );
                                        }
                                    }
                                });
                            }
                        });
                });
            } else {
                ui.label(crate::language::text(
                    language,
                    "win11_core_state_read_only",
                ));
            }
        });
    }

    fn start_system_state_read(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let Some(resources) = self.resources.clone() else {
            self.error = Some(
                crate::language::text(language, "win11_core_error_load_before_state").to_owned(),
            );
            return;
        };
        self.state_loading = true;
        self.state_snapshot = None;
        self.error = None;
        self.notice = None;
        let provider = Arc::clone(&self.provider);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = provider
                .read_system_state(&resources, Win11DebloatSystemStateContext::CurrentUser)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::SystemState(result));
        });
    }

    fn use_detected_system_state_for_draft(&mut self, language: crate::language::Language) {
        let (Some(resources), Some(profile), Some(snapshot)) =
            (&self.resources, &self.profile, &self.state_snapshot)
        else {
            return;
        };
        let updated =
            apply_win11_debloat_detected_system_state(profile, &resources.catalog, snapshot);
        if updated != *profile {
            self.profile = Some(updated);
            self.invalidate_preview();
            #[cfg(windows)]
            self.invalidate_app_removal();
            #[cfg(windows)]
            self.invalidate_store_confirmation();
            #[cfg(windows)]
            self.invalidate_widgets_removal();
            #[cfg(windows)]
            self.invalidate_optional_feature();
            self.notice = Some(
                crate::language::text(language, "win11_core_notice_states_applied").to_owned(),
            );
        } else {
            self.notice = Some(
                crate::language::text(language, "win11_core_notice_states_unchanged").to_owned(),
            );
        }
    }

    fn render_tweaks(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.label(crate::language::text(
            language,
            "win11_core_search_features",
        ));
        ui.text_edit_singleline(&mut self.feature_search);
        let (Some(resources), Some(profile)) = (&self.resources, &self.profile) else {
            return;
        };
        let query = self.feature_search.trim().to_lowercase();
        let feature_matches = |feature: &app_core::win11_debloat::Win11DebloatFeature| {
            query.is_empty()
                || feature.id.to_lowercase().contains(&query)
                || feature.label.to_lowercase().contains(&query)
                || feature.tooltip.to_lowercase().contains(&query)
        };
        let grouped_ids = resources
            .catalog
            .ui_groups
            .iter()
            .flat_map(|group| group.values.iter())
            .flat_map(|value| value.feature_ids.iter())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut feature_updates = Vec::new();
        for category in &resources.catalog.categories {
            let features = resources
                .catalog
                .features
                .iter()
                .filter(|feature| feature.category.eq_ignore_ascii_case(&category.id))
                .filter(|feature| !grouped_ids.contains(&feature.id))
                .filter(|feature| feature_matches(feature))
                .collect::<Vec<_>>();
            let groups = resources
                .catalog
                .ui_groups
                .iter()
                .filter(|group| group.category.eq_ignore_ascii_case(&category.id))
                .filter(|group| {
                    group.label.to_lowercase().contains(&query)
                        || group
                            .values
                            .iter()
                            .any(|value| value.label.to_lowercase().contains(&query))
                })
                .collect::<Vec<_>>();
            if features.is_empty() && groups.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(category.name.as_str())
                .default_open(!query.is_empty())
                .show(ui, |ui| {
                    for group in groups {
                        render_choice_group(
                            ui,
                            group,
                            &profile.feature_states,
                            &mut feature_updates,
                            language,
                        );
                    }
                    for feature in features {
                        let mut enabled = profile
                            .feature_states
                            .get(&feature.id)
                            .copied()
                            .unwrap_or(false);
                        if ui.checkbox(&mut enabled, feature.label.as_str()).changed() {
                            feature_updates.push((feature.id.clone(), enabled));
                        }
                        if !feature.tooltip.is_empty() {
                            ui.label(egui::RichText::new(feature.tooltip.as_str()).small().weak());
                        }
                    }
                });
        }
        let unlisted = resources
            .catalog
            .features
            .iter()
            .filter(|feature| {
                !resources
                    .catalog
                    .categories
                    .iter()
                    .any(|category| category.id.eq_ignore_ascii_case(&feature.category))
            })
            .filter(|feature| !grouped_ids.contains(&feature.id))
            .filter(|feature| feature_matches(feature))
            .collect::<Vec<_>>();
        let unlisted_groups = resources
            .catalog
            .ui_groups
            .iter()
            .filter(|group| {
                !group.category.is_empty()
                    && !resources
                        .catalog
                        .categories
                        .iter()
                        .any(|category| category.id.eq_ignore_ascii_case(&group.category))
            })
            .filter(|group| {
                query.is_empty()
                    || group.label.to_lowercase().contains(&query)
                    || group
                        .values
                        .iter()
                        .any(|value| value.label.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        if !unlisted.is_empty() || !unlisted_groups.is_empty() {
            egui::CollapsingHeader::new(crate::language::text(
                language,
                "win11_core_other_features",
            ))
            .default_open(!query.is_empty())
            .show(ui, |ui| {
                for group in unlisted_groups {
                    render_choice_group(
                        ui,
                        group,
                        &profile.feature_states,
                        &mut feature_updates,
                        language,
                    );
                }
                for feature in unlisted {
                    let mut enabled = profile
                        .feature_states
                        .get(&feature.id)
                        .copied()
                        .unwrap_or(false);
                    if ui.checkbox(&mut enabled, feature.label.as_str()).changed() {
                        feature_updates.push((feature.id.clone(), enabled));
                    }
                    if !feature.tooltip.is_empty() {
                        ui.label(egui::RichText::new(feature.tooltip.as_str()).small().weak());
                    }
                }
            });
        }
        for group in resources.catalog.ui_groups.iter().filter(|group| {
            group.category.is_empty()
                && (query.is_empty()
                    || group.label.to_lowercase().contains(&query)
                    || group
                        .values
                        .iter()
                        .any(|value| value.label.to_lowercase().contains(&query)))
        }) {
            render_choice_group(
                ui,
                group,
                &profile.feature_states,
                &mut feature_updates,
                language,
            );
        }
        if !feature_updates.is_empty() {
            if let Some(profile) = self.profile.as_mut() {
                for (feature_id, enabled) in feature_updates {
                    if let Err(error) =
                        set_win11_debloat_feature(profile, &resources.catalog, &feature_id, enabled)
                    {
                        self.error = Some(error.to_string());
                        break;
                    }
                }
            }
            self.invalidate_preview();
            #[cfg(windows)]
            self.invalidate_app_removal();
            #[cfg(windows)]
            self.invalidate_store_confirmation();
            #[cfg(windows)]
            self.invalidate_widgets_removal();
            #[cfg(windows)]
            self.invalidate_optional_feature();
        }
    }

    fn render_apps(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        #[cfg(not(windows))]
        let _ = other_operations_busy;
        #[cfg(windows)]
        let removal_running = self.app_removal.running || self.start_menu.running;
        #[cfg(not(windows))]
        let removal_running = false;
        ui.add_enabled_ui(!removal_running, |ui| self.render_app_catalog(ui, language));
        #[cfg(windows)]
        win11_debloat_removal::render_controls(self, ui, other_operations_busy, language);
        #[cfg(windows)]
        win11_debloat_store::render(self, ui, other_operations_busy, language);
        #[cfg(windows)]
        win11_debloat_widgets::render(self, ui, other_operations_busy, language);
        #[cfg(windows)]
        win11_debloat_optional_feature::render(self, ui, other_operations_busy, language);
        #[cfg(windows)]
        win11_debloat_edge::render(self, ui, other_operations_busy, language);
        #[cfg(windows)]
        win11_debloat_start_menu::render(self, ui, other_operations_busy, language);
    }

    fn render_app_catalog(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        #[cfg(windows)]
        win11_debloat_inventory::render_filter(self, ui, language);
        let Some(resources) = &self.resources else {
            return;
        };
        let Some(profile) = self.profile.as_ref() else {
            return;
        };
        let current_selection =
            selected_win11_debloat_app_ids_for_removal(profile, &resources.apps)
                .unwrap_or_else(|_| profile.selected_app_ids.clone());
        ui.label(
            crate::language::text(language, "win11_apps_selected_count")
                .replace("{count}", &current_selection.len().to_string()),
        );
        let mut selection_override = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::language::text(
                    language,
                    "win11_apps_select_defaults",
                ))
                .clicked()
            {
                selection_override = Some(
                    resources
                        .apps
                        .apps
                        .iter()
                        .filter(|app| app.selected_by_default)
                        .flat_map(|app| app.app_ids.iter().cloned())
                        .collect::<BTreeSet<_>>(),
                );
            }
            for preset in &resources.apps.presets {
                if ui.button(preset.name.as_str()).clicked() {
                    selection_override = Some(
                        resources
                            .apps
                            .apps
                            .iter()
                            .filter(|app| {
                                app.app_ids.iter().any(|app_id| {
                                    preset
                                        .app_ids
                                        .iter()
                                        .any(|id| id.eq_ignore_ascii_case(app_id))
                                })
                            })
                            .flat_map(|app| app.app_ids.iter().cloned())
                            .collect::<BTreeSet<_>>(),
                    );
                }
            }
        });
        if let Some(selection) = selection_override {
            if let Some(profile) = self.profile.as_mut() {
                profile.selected_app_ids = selection;
            }
            self.preview = None;
            #[cfg(windows)]
            self.invalidate_app_removal();
            #[cfg(windows)]
            {
                self.registry_protection.current_apply_backup = None;
                self.registry_protection.apply_confirmed = false;
                self.registry_protection.apply_confirmation.clear();
            }
        }
        ui.horizontal(|ui| {
            ui.label(crate::language::text(language, "win11_apps_search"));
            ui.text_edit_singleline(&mut self.app_search);
        });
        let query = self.app_search.clone();
        let Some(resources) = &self.resources else {
            return;
        };
        let searched = search_win11_debloat_app_indices(&resources.apps, &query);
        #[cfg(windows)]
        let visible = if self.installed_apps.enabled {
            if let Some(installed) = &self.installed_apps.indices {
                searched
                    .into_iter()
                    .filter(|index| installed.contains(index))
                    .collect::<Vec<_>>()
            } else {
                searched
            }
        } else {
            searched
        };
        #[cfg(not(windows))]
        let visible = searched;
        let selected_ids = self
            .profile
            .as_ref()
            .and_then(|profile| {
                selected_win11_debloat_app_ids_for_removal(profile, &resources.apps).ok()
            })
            .or_else(|| {
                self.profile
                    .as_ref()
                    .map(|profile| profile.selected_app_ids.clone())
            })
            .unwrap_or_default();
        let mut selection_updates = Vec::new();
        let total_selected_apps = resources
            .apps
            .apps
            .iter()
            .filter(|app| {
                app.app_ids
                    .iter()
                    .any(|app_id| selected_ids.contains(app_id))
            })
            .count();
        let visible_selected_apps = visible
            .iter()
            .filter(|index| {
                resources.apps.apps[**index]
                    .app_ids
                    .iter()
                    .any(|app_id| selected_ids.contains(app_id))
            })
            .count();
        #[cfg(windows)]
        let installed_filter_enabled = self.installed_apps.enabled;
        #[cfg(not(windows))]
        let installed_filter_enabled = false;
        if installed_filter_enabled || !query.trim().is_empty() {
            let hidden_selected = total_selected_apps.saturating_sub(visible_selected_apps);
            ui.label(
                crate::language::text(language, "win11_apps_visible_count")
                    .replace("{count}", &visible.len().to_string()),
            );
            if hidden_selected > 0 {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "win11_apps_hidden_selected")
                        .replace("{count}", &hidden_selected.to_string()),
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::language::text(language, "win11_apps_select_visible"))
                .clicked()
            {
                selection_updates.extend(
                    visible
                        .iter()
                        .map(|index| (resources.apps.apps[*index].app_ids.clone(), true)),
                );
            }
            if ui
                .button(crate::language::text(language, "win11_apps_clear_visible"))
                .clicked()
            {
                selection_updates.extend(
                    visible
                        .iter()
                        .map(|index| (resources.apps.apps[*index].app_ids.clone(), false)),
                );
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("win11_debloat_app_catalog")
            .max_height(460.0)
            .show(ui, |ui| {
                for index in &visible {
                    let app: &Win11DebloatApp = &resources.apps.apps[*index];
                    let selected = app
                        .app_ids
                        .iter()
                        .any(|app_id| selected_ids.contains(app_id));
                    let profile = self.profile.as_ref();
                    let forced_by_feature = app.app_ids.iter().any(|app_id| {
                        profile.is_some_and(|profile| {
                            profile
                                .feature_states
                                .get("RemoveGamingApps")
                                .copied()
                                .unwrap_or(false)
                                && app_core::win11_debloat::WIN11_DEBLOAT_GAMING_APP_IDS
                                    .contains(&app_id.as_str())
                                || profile
                                    .feature_states
                                    .get("RemoveHPApps")
                                    .copied()
                                    .unwrap_or(false)
                                    && app_core::win11_debloat::WIN11_DEBLOAT_HP_APP_IDS
                                        .contains(&app_id.as_str())
                        })
                    });
                    let mut next_selected = selected;
                    ui.add_enabled(
                        !forced_by_feature,
                        egui::Checkbox::new(&mut next_selected, app.friendly_name.as_str()),
                    )
                    .on_hover_text(format!(
                        "{}\n{}",
                        app.description,
                        app.app_ids.join(", ")
                    ));
                    if next_selected != selected {
                        selection_updates.push((app.app_ids.clone(), next_selected));
                    }
                }
            });
        if !selection_updates.is_empty() {
            if let Some(profile) = self.profile.as_mut() {
                for (app_ids, selected) in selection_updates {
                    for app_id in app_ids {
                        if selected {
                            profile.selected_app_ids.insert(app_id);
                        } else {
                            profile.selected_app_ids.remove(&app_id);
                        }
                    }
                }
            }
            self.invalidate_preview();
            #[cfg(windows)]
            self.invalidate_app_removal();
        }
    }

    fn render_deployment(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let Some(resources) = &self.resources else {
            return;
        };
        let Some(profile) = &self.profile else { return };
        let initial_scope = profile.app_removal_scope;
        let initial_restart = profile.restart_explorer;
        let restore_feature_enabled = profile
            .feature_states
            .get("CreateRestorePoint")
            .copied()
            .unwrap_or(false);
        let can_create_restore_point = resources
            .catalog
            .features
            .iter()
            .any(|feature| feature.id == "CreateRestorePoint");
        ui.heading(crate::language::text(language, "win11_deploy_heading"));
        let mut current_user =
            initial_scope == app_core::win11_debloat::Win11DebloatAppRemovalScope::CurrentUser;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(
                &mut current_user,
                false,
                crate::language::text(language, "win11_deploy_all_users"),
            );
            ui.radio_value(
                &mut current_user,
                true,
                crate::language::text(language, "win11_deploy_current_user"),
            );
        });
        let scope_changed = current_user
            != (initial_scope == app_core::win11_debloat::Win11DebloatAppRemovalScope::CurrentUser);
        let mut changed = scope_changed;
        let mut restart = initial_restart;
        changed |= ui
            .checkbox(
                &mut restart,
                crate::language::text(language, "win11_deploy_restart_explorer"),
            )
            .changed();
        if restart {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "win11_deploy_explorer_warning"),
            );
        }
        let mut create_restore_point = restore_feature_enabled;
        if can_create_restore_point {
            if ui
                .checkbox(
                    &mut create_restore_point,
                    crate::language::text(language, "win11_deploy_restore_point"),
                )
                .changed()
            {
                changed = true;
            }
        }
        if changed {
            if let Some(profile) = self.profile.as_mut() {
                profile.app_removal_scope = if current_user {
                    app_core::win11_debloat::Win11DebloatAppRemovalScope::CurrentUser
                } else {
                    app_core::win11_debloat::Win11DebloatAppRemovalScope::AllUsers
                };
                profile.restart_explorer = restart;
                if create_restore_point != restore_feature_enabled {
                    if let Err(error) = set_win11_debloat_feature(
                        profile,
                        &resources.catalog,
                        "CreateRestorePoint",
                        create_restore_point,
                    ) {
                        self.error = Some(error.to_string());
                    }
                }
            }
            self.invalidate_preview();
            #[cfg(windows)]
            if scope_changed {
                self.invalidate_app_removal();
            }
        }
        ui.separator();
        ui.label(crate::language::text(language, "win11_deploy_profile_only"));
    }

    fn render_preview(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if self.previewing {
            crate::loading(
                ui,
                crate::language::text(language, "win11_core_preview_loading"),
            );
        }
        let Some(preview) = &self.preview else { return };
        ui.separator();
        ui.heading(
            crate::language::text(language, "win11_core_preview_title")
                .replace("{count}", &preview.len().to_string()),
        );
        if preview.is_empty() {
            ui.label(crate::language::text(language, "win11_core_preview_empty"));
            return;
        }
        ui.label(crate::language::text(
            language,
            "win11_core_preview_read_only",
        ));
        egui::ScrollArea::vertical()
            .id_salt("win11_debloat_registry_preview")
            .max_height(360.0)
            .show(ui, |ui| {
                for row in preview.iter().take(500) {
                    let operation = &row.operation;
                    let value = operation
                        .value_name
                        .as_deref()
                        .unwrap_or(crate::language::text(language, "win11_core_default_value"));
                    ui.group(|ui| {
                        ui.label(egui::RichText::new(row.feature_id.as_str()).strong());
                        ui.label(format!("{}\\{}", operation.key_path, value));
                        ui.label(describe_operation(&operation.kind, language));
                    });
                }
                if preview.len() > 500 {
                    ui.label(
                        crate::language::text(language, "win11_core_preview_limit")
                            .replace("{count}", &preview.len().to_string()),
                    );
                }
            });
    }

    fn start_load(&mut self) {
        if self.loading {
            return;
        }
        self.load_attempted = true;
        self.loading = true;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = provider
                .load_resources()
                .map_err(|error| error.to_string())
                .and_then(|resources| {
                    let path = provider
                        .last_used_settings_path()
                        .map_err(|error| error.to_string())?;
                    let profile = match read_optional_profile(&path, &resources) {
                        Ok(Some(profile)) => profile,
                        Ok(None) => default_win11_debloat_profile(
                            &resources.catalog,
                            &resources.apps,
                            &resources.defaults,
                        ),
                        Err(error) => return Err(error),
                    };
                    Ok((resources, profile))
                });
            let _ = sender.send(WorkerMessage::Loaded(result));
        });
    }

    fn start_preview(&mut self) {
        let (Some(resources), Some(profile)) = (&self.resources, &self.profile) else {
            return;
        };
        let resources = resources.clone();
        let profile = profile.clone();
        self.invalidate_preview();
        self.previewing = true;
        self.error = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = build_win11_debloat_registry_preview(
                &profile,
                &resources.catalog,
                &resources.apps,
                &resources.registry_files,
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Preview(result));
        });
    }

    fn start_save(&mut self) {
        let (Some(resources), Some(profile)) = (&self.resources, &self.profile) else {
            return;
        };
        self.transferring = true;
        self.error = None;
        let resources = resources.clone();
        let profile = profile.clone();
        let provider = Arc::clone(&self.provider);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = serde_json::to_string_pretty(&profile)
                .map_err(|error| format!("Serialize Win11 Debloat selection: {error}"))
                .and_then(|json| {
                    provider
                        .save_last_used_settings(&json, &resources)
                        .map_err(|error| error.to_string())
                });
            let _ = sender.send(WorkerMessage::Saved(result));
        });
    }

    fn begin_import(&mut self, language: crate::language::Language) {
        let Some(resources) = self.resources.as_ref() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                crate::language::text(language, "win11_transfer_file_filter"),
                &["json"],
            )
            .pick_file()
        else {
            return;
        };
        self.transferring = true;
        self.error = None;
        let catalog = resources.catalog.clone();
        let apps = resources.apps.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = read_bounded_config(&path).and_then(|json| {
                summarize_win11_debloat_config_categories(&json, &catalog, &apps)
                    .map(|summaries| (json, summaries))
                    .map_err(|error| error.to_string())
            });
            let _ = sender.send(WorkerMessage::ImportFile(result));
        });
    }

    fn begin_export(&mut self) {
        let Some(profile) = &self.profile else {
            return;
        };
        let summaries = summarize_win11_debloat_profile_categories(profile);
        let selected = summaries.iter().map(|summary| summary.enabled).collect();
        self.transfer_dialog = Some(TransferDialog {
            mode: TransferMode::Export,
            summaries,
            selected,
            import_json: None,
        });
    }

    fn show_transfer_dialog(
        &mut self,
        context: &egui::Context,
        language: crate::language::Language,
    ) {
        let Some(mut dialog) = self.transfer_dialog.take() else {
            return;
        };
        let title = match dialog.mode {
            TransferMode::Import => crate::language::text(language, "win11_transfer_import_title"),
            TransferMode::Export => crate::language::text(language, "win11_transfer_export_title"),
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancelled = false;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(match dialog.mode {
                    TransferMode::Import => {
                        crate::language::text(language, "win11_transfer_import_description")
                    }
                    TransferMode::Export => {
                        crate::language::text(language, "win11_transfer_export_description")
                    }
                });
                for (index, summary) in dialog.summaries.iter().enumerate() {
                    let detail = format!(
                        "{} · {}",
                        config_category_label(summary.category, language),
                        summary.detail
                    );
                    ui.checkbox(&mut dialog.selected[index], detail);
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(crate::language::text(language, "win11_transfer_cancel"))
                        .clicked()
                    {
                        cancelled = true;
                    }
                    if ui
                        .button(match dialog.mode {
                            TransferMode::Import => {
                                crate::language::text(language, "win11_transfer_import_confirm")
                            }
                            TransferMode::Export => {
                                crate::language::text(language, "win11_transfer_export_confirm")
                            }
                        })
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if cancelled {
            open = false;
        }
        if confirm {
            let selected = dialog
                .summaries
                .iter()
                .zip(&dialog.selected)
                .filter_map(|(summary, selected)| selected.then_some(summary.category))
                .collect::<Vec<_>>();
            let mode = dialog.mode;
            let json = dialog.import_json.take();
            self.finish_transfer(mode, selected, json, language);
        } else if open {
            self.transfer_dialog = Some(dialog);
        }
    }

    fn finish_transfer(
        &mut self,
        mode: TransferMode,
        categories: Vec<Win11DebloatConfigCategory>,
        import_json: Option<String>,
        language: crate::language::Language,
    ) {
        if categories.is_empty() {
            self.error = Some(
                crate::language::text(language, "win11_transfer_error_no_category").to_owned(),
            );
            return;
        }
        let (Some(resources), Some(profile)) = (&self.resources, &self.profile) else {
            return;
        };
        match mode {
            TransferMode::Import => {
                let Some(json) = import_json else {
                    self.error = Some(
                        crate::language::text(language, "win11_transfer_error_file_unavailable")
                            .to_owned(),
                    );
                    return;
                };
                let resources = resources.clone();
                let profile = profile.clone();
                let sender = self.sender.clone();
                self.transferring = true;
                self.error = None;
                thread::spawn(move || {
                    let result = import_win11_debloat_config_categories(
                        &json,
                        &categories,
                        &profile,
                        &resources.catalog,
                        &resources.apps,
                    )
                    .map_err(|error| error.to_string());
                    let _ = sender.send(WorkerMessage::Imported(result));
                });
            }
            TransferMode::Export => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        crate::language::text(language, "win11_transfer_file_filter"),
                        &["json"],
                    )
                    .set_file_name("Win11DebloatConfig.json")
                    .save_file()
                else {
                    return;
                };
                let json = match serialize_win11_debloat_config_categories(
                    profile,
                    &categories,
                    &resources.catalog,
                    &resources.apps,
                ) {
                    Ok(json) => json,
                    Err(error) => {
                        self.error = Some(error.to_string());
                        return;
                    }
                };
                let sender = self.sender.clone();
                self.transferring = true;
                self.error = None;
                thread::spawn(move || {
                    let result = write_export_config(&path, json.as_bytes()).map(|()| path);
                    let _ = sender.send(WorkerMessage::Exported(result));
                });
            }
        }
    }
}

fn config_category_label(
    category: Win11DebloatConfigCategory,
    language: crate::language::Language,
) -> &'static str {
    match category {
        Win11DebloatConfigCategory::Applications => {
            crate::language::text(language, "win11_transfer_category_apps")
        }
        Win11DebloatConfigCategory::SystemTweaks => {
            crate::language::text(language, "win11_transfer_category_tweaks")
        }
        Win11DebloatConfigCategory::DeploymentSettings => {
            crate::language::text(language, "win11_transfer_category_deployment")
        }
    }
}

fn describe_operation(
    kind: &Win11DebloatRegistryOperationKind,
    language: crate::language::Language,
) -> String {
    match kind {
        Win11DebloatRegistryOperationKind::CreateKey => {
            crate::language::text(language, "win11_core_operation_create_key").to_owned()
        }
        Win11DebloatRegistryOperationKind::DeleteKey => {
            crate::language::text(language, "win11_core_operation_delete_key").to_owned()
        }
        Win11DebloatRegistryOperationKind::DeleteValue => {
            crate::language::text(language, "win11_core_operation_delete_value").to_owned()
        }
        Win11DebloatRegistryOperationKind::SetValue(value) => match value {
            Win11DebloatRegistryValue::String(value) => {
                let value = value.chars().take(160).collect::<String>();
                crate::language::text(language, "win11_core_operation_set_string")
                    .replace("{value}", &value)
            }
            Win11DebloatRegistryValue::DWord(value) => {
                crate::language::text(language, "win11_core_operation_set_dword")
                    .replace("{value}", &value.to_string())
            }
            Win11DebloatRegistryValue::Binary(value) => {
                crate::language::text(language, "win11_core_operation_set_binary")
                    .replace("{count}", &value.len().to_string())
            }
        },
    }
}

fn system_state_for_feature<'a>(
    snapshot: &'a app_core::win11_debloat::Win11DebloatSystemStateSnapshot,
    feature_id: &str,
) -> Option<&'a Win11DebloatSystemFeatureState> {
    snapshot
        .special_feature_states
        .iter()
        .chain(snapshot.registry_feature_states.iter())
        .find(|(known_id, _)| known_id.eq_ignore_ascii_case(feature_id))
        .map(|(_, state)| state)
}

fn render_choice_group(
    ui: &mut egui::Ui,
    group: &app_core::win11_debloat::Win11DebloatUiGroup,
    feature_states: &std::collections::BTreeMap<String, bool>,
    updates: &mut Vec<(String, bool)>,
    language: crate::language::Language,
) {
    ui.group(|ui| {
        ui.label(egui::RichText::new(group.label.as_str()).strong());
        if !group.tooltip.is_empty() {
            ui.label(egui::RichText::new(group.tooltip.as_str()).small().weak());
        }
        let active = group.values.iter().position(|value| {
            !value.feature_ids.is_empty()
                && value
                    .feature_ids
                    .iter()
                    .all(|id| feature_states.get(id).copied().unwrap_or(false))
        });
        for (index, value) in group.values.iter().enumerate() {
            if ui
                .radio(active == Some(index), value.label.as_str())
                .clicked()
            {
                if let Some(feature_id) = value.feature_ids.first() {
                    updates.push((feature_id.clone(), true));
                }
            }
        }
        if ui
            .radio(
                active.is_none(),
                crate::language::text(language, "win11_core_no_selection"),
            )
            .clicked()
        {
            if let Some(feature_id) = group
                .values
                .iter()
                .flat_map(|value| value.feature_ids.iter())
                .next()
            {
                updates.push((feature_id.clone(), false));
            }
        }
    });
}

fn read_optional_profile(
    path: &std::path::Path,
    resources: &Win11DebloatResources,
) -> Result<Option<Win11DebloatProfile>, String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Read saved Win11 Debloat profile metadata: {error}"
            ))
        }
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("The saved Win11 Debloat profile is not a regular file.".to_owned());
    }
    let json = read_bounded_config(path)?;
    parse_win11_debloat_config_profile(&json, &resources.catalog, &resources.apps)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn read_bounded_config(path: &std::path::Path) -> Result<String, String> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Win11 Debloat configuration must use the .json extension.".to_owned());
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Read Win11 Debloat configuration metadata: {error}"))?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64
    {
        return Err(
            "Win11 Debloat configuration must be a regular file no larger than 4 MiB.".to_owned(),
        );
    }
    let file =
        File::open(path).map_err(|error| format!("Open Win11 Debloat configuration: {error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((MAX_WIN11_DEBLOAT_CONFIG_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Read Win11 Debloat configuration: {error}"))?;
    if bytes.len() > MAX_WIN11_DEBLOAT_CONFIG_BYTES {
        return Err("Win11 Debloat configuration exceeds the 4 MiB limit.".to_owned());
    }
    String::from_utf8(bytes)
        .map_err(|error| format!("Win11 Debloat configuration is not UTF-8: {error}"))
}

fn write_export_config(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Win11 Debloat export path must use the .json extension.".to_owned());
    }
    if bytes.len() > MAX_WIN11_DEBLOAT_CONFIG_BYTES {
        return Err("Win11 Debloat export exceeds the 4 MiB size limit.".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Win11 Debloat export path has no parent directory.".to_owned())?;
    let parent_metadata = std::fs::metadata(parent)
        .map_err(|error| format!("Read Win11 Debloat export directory: {error}"))?;
    if !parent_metadata.is_dir() {
        return Err("Win11 Debloat export directory is not a folder.".to_owned());
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("Win11 Debloat export target must be a regular file.".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Read Win11 Debloat export target: {error}")),
    }
    std::fs::write(path, bytes)
        .map_err(|error| format!("Export Win11 Debloat configuration: {error}"))
}
