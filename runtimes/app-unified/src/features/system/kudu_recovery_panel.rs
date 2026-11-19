use app_core::kudu_recovery::{
    KUDU_RECOVERY_PAGE_SIZE, KuduRecoveryEntry, KuduRecoveryListing, KuduRecoveryProvider,
    KuduRecoveryTarget,
};
use app_core::kudu_registry_backup::{
    KuduRegistryBackupProvider, RegistryBackup, RegistryBackupBlock, RegistryBackupSource,
    RegistryRestoreResult,
};
use eframe::egui;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

type ListingReceiver = mpsc::Receiver<Result<KuduRecoveryListing, String>>;
type RegistryListReceiver = mpsc::Receiver<Result<Vec<RegistryBackup>, String>>;
type OperationReceiver = mpsc::Receiver<RecoveryOperationResult>;

enum RecoveryOperationResult {
    RestoreEntry(Result<KuduRecoveryEntry, String>),
    RemoveEntry(Result<(), String>),
    RegistryRestore(Result<RegistryRestoreResult, String>),
    RegistryReveal(Result<(), String>),
    RegistryOpenFolder(Result<(), String>),
    Export(Result<(), String>),
}

pub(super) struct KuduRecoveryPanel {
    provider: Arc<dyn KuduRecoveryProvider>,
    registry_backup_provider: Arc<dyn KuduRegistryBackupProvider>,
    listing: Option<KuduRecoveryListing>,
    registry_backups: Option<Vec<RegistryBackup>>,
    listing_receiver: Option<ListingReceiver>,
    registry_receiver: Option<RegistryListReceiver>,
    operation_receiver: Option<OperationReceiver>,
    listing_requested: bool,
    listing_loaded: bool,
    registry_requested: bool,
    registry_loaded: bool,
    offset: usize,
    error: Option<String>,
    registry_error: Option<String>,
    message: Option<String>,
    message_warning: bool,
    remove_confirmation: Option<(String, bool)>,
    restore_confirmation: Option<KuduRecoveryEntry>,
    registry_restore_confirmation: Option<RegistryBackup>,
    history_events: Vec<(String, String, String)>,
}

impl KuduRecoveryPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduRecoveryProvider>,
        registry_backup_provider: Arc<dyn KuduRegistryBackupProvider>,
    ) -> Self {
        Self {
            provider,
            registry_backup_provider,
            listing: None,
            registry_backups: None,
            listing_receiver: None,
            registry_receiver: None,
            operation_receiver: None,
            listing_requested: false,
            listing_loaded: false,
            registry_requested: false,
            registry_loaded: false,
            offset: 0,
            error: None,
            registry_error: None,
            message: None,
            message_warning: false,
            remove_confirmation: None,
            restore_confirmation: None,
            registry_restore_confirmation: None,
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.listing_receiver.is_some()
            || self.registry_receiver.is_some()
            || self.operation_receiver.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        self.offset = 0;
        self.listing = None;
        self.registry_backups = None;
        self.registry_loaded = false;
        self.error = None;
        self.registry_error = None;
        self.listing_requested = true;
        self.registry_requested = true;
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(
        &mut self,
        context: &egui::Context,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        self.poll_listing(language);
        self.poll_registry_list(language);
        self.poll_operation(language);
        if !other_operations_busy && !self.busy() {
            if self.listing_requested {
                self.listing_requested = false;
                self.start_listing();
            } else if self.registry_requested {
                self.registry_requested = false;
                self.start_registry_list();
            }
        }
        if self.busy() {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.listing_loaded && self.listing_receiver.is_none() {
            self.listing_requested = true;
            self.registry_requested = true;
        }
        egui::ScrollArea::vertical()
            .id_salt("unified_kudu_recovery_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading(recovery_text(language, "recovery_title"));
                    ui.label(recovery_text(language, "recovery_description"));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(recovery_text(
                                    language,
                                    "recovery_refresh_records",
                                )),
                            )
                            .clicked()
                        {
                            self.offset = 0;
                            self.listing = None;
                            self.listing_requested = true;
                        }
                        if ui
                            .add_enabled(
                                self.listing
                                    .as_ref()
                                    .is_some_and(|listing| listing.total > 0)
                                    && !self.busy()
                                    && !other_operations_busy,
                                egui::Button::new(recovery_text(language, "recovery_export_json")),
                            )
                            .clicked()
                        {
                            self.choose_export_path(language);
                        }
                    });
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    if let Some(message) = &self.message {
                        ui.colored_label(
                            if self.message_warning {
                                app_material::warning()
                            } else {
                                app_material::success()
                            },
                            message,
                        );
                    }
                    self.render_registry_backups(ui, theme, other_operations_busy, language);
                    self.render_recovery_entries(ui, theme, other_operations_busy, language);
                });
            });
        self.render_confirmations(ui.ctx(), theme, other_operations_busy, language);
    }

    fn start_listing(&mut self) {
        if self.busy() {
            return;
        }
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let offset = self.offset;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list_page(offset));
        });
        self.listing_receiver = Some(receiver);
    }

    fn start_registry_list(&mut self) {
        if self.busy() {
            return;
        }
        self.registry_error = None;
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list_backups());
        });
        self.registry_receiver = Some(receiver);
    }

    fn poll_listing(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.listing_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(listing)) => {
                self.listing = Some(listing);
                self.listing_loaded = true;
                self.error = None;
                self.listing_receiver = None;
            }
            Ok(Err(error)) => {
                self.listing_loaded = true;
                self.error = Some(error);
                self.listing_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.listing_loaded = true;
                self.error = Some(recovery_text(language, "recovery_error_reader").to_owned());
                self.listing_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_registry_list(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.registry_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(backups)) => {
                self.registry_backups = Some(backups);
                self.registry_loaded = true;
                self.registry_error = None;
                self.registry_receiver = None;
            }
            Ok(Err(error)) => {
                self.registry_loaded = false;
                self.registry_error = Some(error);
                self.registry_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.registry_loaded = false;
                self.registry_error =
                    Some(recovery_text(language, "recovery_error_registry_reader").to_owned());
                self.registry_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_operation(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(operation) => {
                self.finish_operation(operation, language);
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error =
                    Some(recovery_text(language, "recovery_error_operation_worker").to_owned());
                self.history_events.push((
                    recovery_text(language, "recovery_history_failed").to_owned(),
                    recovery_text(language, "recovery_title").to_owned(),
                    recovery_text(language, "recovery_error_operation_worker").to_owned(),
                ));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn finish_operation(
        &mut self,
        operation: RecoveryOperationResult,
        language: crate::language::Language,
    ) {
        match operation {
            RecoveryOperationResult::RestoreEntry(Ok(entry)) => {
                let conflict = entry.status == "conflict";
                self.message_warning = conflict;
                self.message = Some(if conflict {
                    recovery_text(language, "recovery_notice_conflict").to_owned()
                } else if entry.status == "restored" {
                    recovery_text(language, "recovery_notice_restored").to_owned()
                } else {
                    recovery_text(language, "recovery_notice_completed_status")
                        .replace("{status}", status_label(language, &entry.status))
                });
                self.error = None;
                self.history_events.push((
                    if conflict {
                        recovery_text(language, "recovery_history_conflict").to_owned()
                    } else {
                        recovery_text(language, "recovery_history_restore").to_owned()
                    },
                    recovery_text(language, "recovery_title").to_owned(),
                    if conflict {
                        recovery_text(language, "recovery_history_conflict_detail").to_owned()
                    } else {
                        recovery_text(language, "recovery_history_restore_detail").to_owned()
                    },
                ));
                self.offset = 0;
                self.listing = None;
                self.listing_requested = true;
            }
            RecoveryOperationResult::RestoreEntry(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history(language, "recovery_history_restore_failed");
            }
            RecoveryOperationResult::RemoveEntry(Ok(())) => {
                self.message =
                    Some(recovery_text(language, "recovery_notice_record_deleted").to_owned());
                self.message_warning = false;
                self.error = None;
                self.history_events.push((
                    recovery_text(language, "recovery_history_record_deleted").to_owned(),
                    recovery_text(language, "recovery_title").to_owned(),
                    recovery_text(language, "recovery_history_record_deleted_detail").to_owned(),
                ));
                self.offset = 0;
                self.listing = None;
                self.listing_requested = true;
            }
            RecoveryOperationResult::RemoveEntry(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history(language, "recovery_history_delete_failed");
            }
            RecoveryOperationResult::RegistryRestore(Ok(result)) => {
                self.message = Some(match result.pre_restore_backup {
                    Some(snapshot) => recovery_text(language, "recovery_notice_registry_snapshot")
                        .replace("{snapshot}", &snapshot),
                    None => recovery_text(language, "recovery_notice_registry_restored").to_owned(),
                });
                self.message_warning = false;
                self.registry_error = None;
                self.registry_backups = None;
                self.registry_loaded = false;
                self.registry_requested = true;
                self.history_events.push((
                    recovery_text(language, "recovery_history_registry_restored").to_owned(),
                    recovery_text(language, "recovery_title").to_owned(),
                    recovery_text(language, "recovery_history_registry_restored_detail").to_owned(),
                ));
            }
            RecoveryOperationResult::RegistryRestore(Err(error)) => {
                self.registry_error = Some(error);
                self.push_failure_history(language, "recovery_history_registry_restore_failed");
            }
            RecoveryOperationResult::RegistryReveal(Ok(())) => {
                self.message =
                    Some(recovery_text(language, "recovery_notice_backup_revealed").to_owned());
                self.message_warning = false;
                self.registry_error = None;
            }
            RecoveryOperationResult::RegistryReveal(Err(error)) => {
                self.registry_error = Some(error);
            }
            RecoveryOperationResult::RegistryOpenFolder(Ok(())) => {
                self.message = Some(
                    recovery_text(language, "recovery_notice_backup_folder_opened").to_owned(),
                );
                self.message_warning = false;
                self.registry_error = None;
            }
            RecoveryOperationResult::RegistryOpenFolder(Err(error)) => {
                self.registry_error = Some(error);
            }
            RecoveryOperationResult::Export(Ok(())) => {
                self.message = Some(recovery_text(language, "recovery_notice_exported").to_owned());
                self.message_warning = false;
                self.error = None;
                self.history_events.push((
                    recovery_text(language, "recovery_history_exported").to_owned(),
                    recovery_text(language, "recovery_title").to_owned(),
                    recovery_text(language, "recovery_history_exported_detail").to_owned(),
                ));
            }
            RecoveryOperationResult::Export(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history(language, "recovery_history_export_failed");
            }
        }
    }

    fn push_failure_history(&mut self, language: crate::language::Language, action_key: &str) {
        self.history_events.push((
            recovery_text(language, action_key).to_owned(),
            recovery_text(language, "recovery_title").to_owned(),
            recovery_text(language, "recovery_history_failed_detail").to_owned(),
        ));
    }

    fn render_registry_backups(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let is_elevated = self.registry_backup_provider.is_elevated();
        let backups = self.registry_backups.clone();
        crate::material_card(ui, theme, |ui| {
            ui.heading(recovery_text(language, "recovery_registry_backups_title"));
            ui.label(recovery_text(
                language,
                "recovery_registry_backups_description",
            ));
            if let Some(error) = &self.registry_error {
                ui.colored_label(app_material::error(), error);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(recovery_text(language, "recovery_refresh_backup_list")),
                    )
                    .clicked()
                {
                    self.registry_backups = None;
                    self.registry_loaded = false;
                    self.registry_requested = true;
                }
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(recovery_text(language, "recovery_open_backup_folder")),
                    )
                    .clicked()
                {
                    self.start_registry_action(None);
                }
            });
            if self.registry_receiver.is_some() || self.registry_requested {
                crate::loading(
                    ui,
                    recovery_text(language, "recovery_loading_registry_backups"),
                );
            }
            if let Some(backups) = backups {
                if backups.is_empty() {
                    ui.label(recovery_text(language, "recovery_no_registry_backups"));
                }
                for backup in &backups {
                    self.render_registry_backup(
                        ui,
                        backup,
                        is_elevated,
                        other_operations_busy,
                        language,
                    );
                }
            } else if !self.registry_loaded && self.registry_error.is_none() {
                ui.label(recovery_text(language, "recovery_registry_background_load"));
            }
        });
    }

    fn render_registry_backup(
        &mut self,
        ui: &mut egui::Ui,
        backup: &RegistryBackup,
        is_elevated: bool,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(&backup.name);
            ui.small(
                recovery_text(language, "recovery_registry_backup_summary")
                    .replace("{source}", registry_source_label(language, backup.source))
                    .replace("{modified}", &backup.modified_at)
                    .replace("{bytes}", &backup.size.to_string()),
            );
            if backup.restorable
                && ui
                    .add_enabled(
                        !self.busy()
                            && !other_operations_busy
                            && (!backup.requires_admin || is_elevated),
                        egui::Button::new(recovery_text(language, "recovery_restore_ellipsis")),
                    )
                    .clicked()
            {
                self.registry_restore_confirmation = Some(backup.clone());
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(recovery_text(language, "recovery_reveal")),
                )
                .clicked()
            {
                self.start_registry_action(Some(backup.name.clone()));
            }
        });
        if !backup.keys.is_empty() {
            ui.monospace(backup.keys.join("\n"));
            if backup.key_count > backup.keys.len() {
                ui.small(recovery_text(language, "recovery_additional_keys").replace(
                    "{count}",
                    &(backup.key_count - backup.keys.len()).to_string(),
                ));
            }
        }
        if let Some(blocked) = backup.blocked {
            ui.colored_label(
                app_material::warning(),
                registry_block_label(language, blocked),
            );
        }
        if backup.restorable && backup.requires_admin && !is_elevated {
            ui.colored_label(
                app_material::warning(),
                recovery_text(language, "recovery_admin_required"),
            );
        }
    }

    fn render_recovery_entries(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.separator();
        ui.heading(recovery_text(language, "recovery_system_records_title"));
        ui.label(recovery_text(
            language,
            "recovery_system_records_description",
        ));
        if self.listing_receiver.is_some() || self.listing_requested {
            crate::loading(ui, recovery_text(language, "recovery_loading_records"));
        }
        let Some(listing) = self.listing.clone() else {
            return;
        };
        ui.label(
            recovery_text(language, "recovery_listing_summary")
                .replace("{total}", &listing.total.to_string())
                .replace("{readable}", &listing.entries.len().to_string())
                .replace("{unreadable}", &listing.unreadable_ids.len().to_string()),
        );
        if listing.total == 0 {
            ui.label(recovery_text(language, "recovery_no_records"));
        }
        if !listing.unreadable_ids.is_empty() {
            crate::material_card(ui, theme, |ui| {
                ui.label(recovery_text(language, "recovery_unreadable_description"));
                for id in &listing.unreadable_ids {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(id);
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(recovery_text(
                                    language,
                                    "recovery_delete_unreadable_ellipsis",
                                )),
                            )
                            .clicked()
                        {
                            self.remove_confirmation = Some((id.clone(), true));
                        }
                    });
                }
            });
        }
        for entry in &listing.entries {
            self.render_entry(ui, theme, entry, other_operations_busy, language);
        }
        if listing.total > 0 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy && self.offset > 0,
                        egui::Button::new(recovery_text(language, "recovery_previous_page")),
                    )
                    .clicked()
                {
                    self.offset = self.offset.saturating_sub(KUDU_RECOVERY_PAGE_SIZE);
                    self.listing = None;
                    self.listing_requested = true;
                }
                let from = self.offset.saturating_add(1).min(listing.total);
                let to = self
                    .offset
                    .saturating_add(KUDU_RECOVERY_PAGE_SIZE)
                    .min(listing.total);
                ui.label(
                    recovery_text(language, "recovery_page_range")
                        .replace("{from}", &from.to_string())
                        .replace("{to}", &to.to_string())
                        .replace("{total}", &listing.total.to_string()),
                );
                if ui
                    .add_enabled(
                        !self.busy()
                            && !other_operations_busy
                            && self.offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE) < listing.total,
                        egui::Button::new(recovery_text(language, "recovery_next_page")),
                    )
                    .clicked()
                {
                    self.offset = self.offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE);
                    self.listing = None;
                    self.listing_requested = true;
                }
            });
        }
    }

    fn render_entry(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        entry: &KuduRecoveryEntry,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&entry.label);
                ui.label(format!(
                    "{} · {}",
                    source_label(language, &entry.source),
                    status_label(language, &entry.status)
                ));
            });
            ui.small(
                recovery_text(language, "recovery_created_updated")
                    .replace("{created}", &entry.created_at)
                    .replace("{updated}", &entry.updated_at),
            );
            ui.monospace(target_label(language, &entry.target));
            ui.columns(2, |columns| {
                render_value(&mut columns[0], language, "recovery_before", &entry.before);
                render_value(&mut columns[1], language, "recovery_after", &entry.after);
            });
            if let Some(error) = &entry.error {
                ui.colored_label(app_material::error(), error);
            }
            ui.horizontal_wrapped(|ui| {
                if entry.status != "restored"
                    && ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Button::new(recovery_text(
                                language,
                                "recovery_restore_setting_ellipsis",
                            )),
                        )
                        .clicked()
                {
                    self.restore_confirmation = Some(entry.clone());
                }
                if entry.status != "pending"
                    && ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Button::new(recovery_text(
                                language,
                                "recovery_delete_record_ellipsis",
                            )),
                        )
                        .clicked()
                {
                    self.remove_confirmation = Some((entry.id.clone(), false));
                }
            });
        });
    }

    fn render_confirmations(
        &mut self,
        context: &egui::Context,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if let Some((id, unreadable)) = self.remove_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(if unreadable {
                recovery_text(language, "recovery_confirm_unreadable_delete_title")
            } else {
                recovery_text(language, "recovery_confirm_delete_title")
            })
            .id(egui::Id::new("unified_kudu_recovery_remove_confirmation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.monospace(&id);
                    ui.colored_label(
                        app_material::warning(),
                        recovery_text(language, "recovery_confirm_delete_body"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(recovery_text(
                                    language,
                                    "recovery_confirm_delete",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(recovery_text(language, "recovery_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if !open || cancel {
                self.remove_confirmation = None;
            } else if confirm {
                self.remove_confirmation = None;
                self.start_remove(id);
            }
        }

        if let Some(entry) = self.restore_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(recovery_text(
                language,
                "recovery_confirm_system_restore_title",
            ))
            .id(egui::Id::new("unified_kudu_recovery_restore_confirmation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(&entry.label);
                    ui.monospace(target_label(language, &entry.target));
                    ui.label(recovery_text(
                        language,
                        "recovery_confirm_system_restore_body",
                    ));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(recovery_text(
                                    language,
                                    "recovery_confirm_restore",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(recovery_text(language, "recovery_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if !open || cancel {
                self.restore_confirmation = None;
            } else if confirm {
                self.restore_confirmation = None;
                self.start_restore(entry.id);
            }
        }

        if let Some(backup) = self.registry_restore_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(recovery_text(
                language,
                "recovery_confirm_registry_restore_title",
            ))
            .id(egui::Id::new(
                "unified_registry_backup_restore_confirmation",
            ))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.monospace(&backup.name);
                    ui.label(recovery_text(
                        language,
                        "recovery_confirm_registry_restore_body",
                    ));
                    for key in &backup.keys {
                        ui.monospace(key);
                    }
                    if backup.key_count > backup.keys.len() {
                        ui.small(recovery_text(language, "recovery_additional_keys").replace(
                            "{count}",
                            &(backup.key_count - backup.keys.len()).to_string(),
                        ));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy()
                                    && !other_operations_busy
                                    && self.registry_backup_provider.is_elevated(),
                                egui::Button::new(recovery_text(
                                    language,
                                    "recovery_restore_save_snapshot",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(recovery_text(language, "recovery_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if !open || cancel {
                self.registry_restore_confirmation = None;
            } else if confirm {
                self.registry_restore_confirmation = None;
                self.start_registry_restore(backup.name);
            }
        }
    }

    fn choose_export_path(&mut self, language: crate::language::Language) {
        let destination = rfd::FileDialog::new()
            .set_file_name("kudu-recovery-history.json")
            .add_filter(recovery_text(language, "recovery_json_filter"), &["json"])
            .save_file();
        if let Some(destination) = destination {
            self.start_export(destination, language);
        }
    }

    fn start_export(&mut self, destination: PathBuf, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider
                .list_all()
                .and_then(|entries| serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string()))
                .and_then(|bytes| write_export_atomically(&destination, &bytes, language));
            let _ = sender.send(RecoveryOperationResult::Export(result));
        });
        self.operation_receiver = Some(receiver);
    }

    fn start_remove(&mut self, id: String) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(RecoveryOperationResult::RemoveEntry(
                provider.remove_entry(&id),
            ));
        });
        self.operation_receiver = Some(receiver);
    }

    fn start_restore(&mut self, id: String) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(RecoveryOperationResult::RestoreEntry(
                provider.restore_entry(&id),
            ));
        });
        self.operation_receiver = Some(receiver);
    }

    fn start_registry_action(&mut self, name: Option<String>) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = match name {
                Some(name) => {
                    RecoveryOperationResult::RegistryReveal(provider.reveal_backup(&name))
                }
                None => RecoveryOperationResult::RegistryOpenFolder(provider.open_backup_folder()),
            };
            let _ = sender.send(result);
        });
        self.operation_receiver = Some(receiver);
    }

    fn start_registry_restore(&mut self, name: String) {
        if self.busy() || !self.registry_backup_provider.is_elevated() {
            return;
        }
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(RecoveryOperationResult::RegistryRestore(
                provider.restore_backup(&name),
            ));
        });
        self.operation_receiver = Some(receiver);
    }
}

fn write_export_atomically(
    destination: &Path,
    bytes: &[u8],
    language: crate::language::Language,
) -> Result<(), String> {
    if !destination.is_absolute() {
        return Err(recovery_text(language, "recovery_error_export_absolute_path").to_owned());
    }
    let parent = destination
        .parent()
        .ok_or_else(|| recovery_text(language, "recovery_error_export_parent").to_owned())?;
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(recovery_text(language, "recovery_error_export_regular_file").to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(recovery_text(language, "recovery_error_export_inspect")
                .replace("{error}", &error.to_string()));
        }
    }
    let file_name = destination
        .file_name()
        .ok_or_else(|| recovery_text(language, "recovery_error_export_filename").to_owned())?
        .to_string_lossy();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| {
            recovery_text(language, "recovery_error_export_time")
                .replace("{error}", &error.to_string())
        })?
        .as_nanos();
    let mut last_error = None;
    for attempt in 0..3 {
        let temporary = parent.join(format!(
            "{file_name}.{}.{timestamp}.{attempt}.tmp",
            std::process::id()
        ));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|error| {
                    recovery_text(language, "recovery_error_export_create")
                        .replace("{error}", &error.to_string())
                })?;
            file.write_all(bytes).map_err(|error| {
                recovery_text(language, "recovery_error_export_write")
                    .replace("{error}", &error.to_string())
            })?;
            file.sync_all().map_err(|error| {
                recovery_text(language, "recovery_error_export_sync")
                    .replace("{error}", &error.to_string())
            })?;
            drop(file);
            replace_export_file(&temporary, destination, language)
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| recovery_text(language, "recovery_error_export").to_owned()))
}

#[cfg(windows)]
fn replace_export_file(
    temporary: &Path,
    destination: &Path,
    language: crate::language::Language,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let target = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        Err(recovery_text(language, "recovery_error_export_replace")
            .replace("{error}", &std::io::Error::last_os_error().to_string()))
    }
}

#[cfg(not(windows))]
fn replace_export_file(
    temporary: &Path,
    destination: &Path,
    language: crate::language::Language,
) -> Result<(), String> {
    fs::rename(temporary, destination).map_err(|error| {
        recovery_text(language, "recovery_error_export_replace")
            .replace("{error}", &error.to_string())
    })
}

fn recovery_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn render_value(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    label_key: &str,
    value: &serde_json::Value,
) {
    ui.label(egui::RichText::new(recovery_text(language, label_key)).strong());
    let text = if value.is_null() {
        recovery_text(language, "recovery_value_not_present").to_owned()
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    };
    ui.add(egui::Label::new(text).wrap());
}

fn target_label(language: crate::language::Language, target: &KuduRecoveryTarget) -> String {
    match target {
        KuduRecoveryTarget::RegistryDword { key, name } => format!("{key} / {name}"),
        KuduRecoveryTarget::RegistryString { key, name } => {
            recovery_text(language, "recovery_target_registry_string")
                .replace("{key}", key)
                .replace("{name}", name)
        }
        KuduRecoveryTarget::TaskEnabled { name } => {
            recovery_text(language, "recovery_target_task").replace("{name}", name)
        }
        KuduRecoveryTarget::ServiceStart { name } => {
            recovery_text(language, "recovery_target_service").replace("{name}", name)
        }
    }
}

fn source_label<'a>(language: crate::language::Language, source: &'a str) -> &'a str {
    match source {
        "privacy" => recovery_text(language, "recovery_source_privacy"),
        "services" => recovery_text(language, "recovery_source_services"),
        "registry" => recovery_text(language, "recovery_source_registry"),
        "" => recovery_text(language, "recovery_source_unknown"),
        _ => source,
    }
}

fn status_label<'a>(language: crate::language::Language, status: &'a str) -> &'a str {
    match status {
        "pending" => recovery_text(language, "recovery_status_pending"),
        "ready" => recovery_text(language, "recovery_status_ready"),
        "restored" => recovery_text(language, "recovery_status_restored"),
        "failed" => recovery_text(language, "recovery_status_failed"),
        "conflict" => recovery_text(language, "recovery_status_conflict"),
        "" => recovery_text(language, "recovery_status_unknown"),
        _ => status,
    }
}

fn registry_source_label(
    language: crate::language::Language,
    source: RegistryBackupSource,
) -> &'static str {
    match source {
        RegistryBackupSource::Registry => {
            recovery_text(language, "recovery_registry_source_registry")
        }
        RegistryBackupSource::ContextMenu => {
            recovery_text(language, "recovery_registry_source_context_menu")
        }
        RegistryBackupSource::PrivacyTraces => {
            recovery_text(language, "recovery_registry_source_privacy")
        }
        RegistryBackupSource::PreRestore => {
            recovery_text(language, "recovery_registry_source_pre_restore")
        }
    }
}

fn registry_block_label(
    language: crate::language::Language,
    blocked: RegistryBackupBlock,
) -> &'static str {
    match blocked {
        RegistryBackupBlock::FullExport => recovery_text(language, "recovery_block_full_export"),
        RegistryBackupBlock::TooLarge => recovery_text(language, "recovery_block_too_large"),
        RegistryBackupBlock::Format => recovery_text(language, "recovery_block_format"),
        RegistryBackupBlock::Deletion => recovery_text(language, "recovery_block_deletion"),
        RegistryBackupBlock::ForbiddenKey => {
            recovery_text(language, "recovery_block_forbidden_key")
        }
        RegistryBackupBlock::Empty => recovery_text(language, "recovery_block_empty"),
        RegistryBackupBlock::Unreadable => recovery_text(language, "recovery_block_unreadable"),
        RegistryBackupBlock::Unverified => recovery_text(language, "recovery_block_unverified"),
        RegistryBackupBlock::ClassesRoot => recovery_text(language, "recovery_block_classes_root"),
    }
}
