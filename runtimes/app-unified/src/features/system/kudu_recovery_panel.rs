use app_core::kudu_recovery::{
    KuduRecoveryEntry, KuduRecoveryListing, KuduRecoveryProvider, KuduRecoveryTarget,
    KUDU_RECOVERY_PAGE_SIZE,
};
use app_core::kudu_registry_backup::{
    KuduRegistryBackupProvider, RegistryBackup, RegistryBackupBlock, RegistryBackupSource,
    RegistryRestoreResult,
};
use eframe::egui;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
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

    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        self.poll_listing();
        self.poll_registry_list();
        self.poll_operation();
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
    ) {
        if !self.listing_loaded && self.listing_receiver.is_none() {
            self.listing_requested = true;
            self.registry_requested = true;
        }
        egui::ScrollArea::vertical()
            .id_salt("unified_kudu_recovery_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading("Kudu recovery center");
                    ui.label("Review recorded Windows system changes and sealed registry backups. Restore actions verify that the current value has not changed unexpectedly.");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new("Refresh recovery records"),
                            )
                            .clicked()
                        {
                            self.offset = 0;
                            self.listing = None;
                            self.listing_requested = true;
                        }
                        if ui
                            .add_enabled(
                                self.listing.as_ref().is_some_and(|listing| listing.total > 0)
                                    && !self.busy()
                                    && !other_operations_busy,
                                egui::Button::new("Export JSON…"),
                            )
                            .clicked()
                        {
                            self.choose_export_path();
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
                    self.render_registry_backups(ui, theme, other_operations_busy);
                    self.render_recovery_entries(ui, theme, other_operations_busy);
                });
            });
        self.render_confirmations(ui.ctx(), theme, other_operations_busy);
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

    fn poll_listing(&mut self) {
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
                self.error = Some("Kudu recovery reader stopped unexpectedly.".to_owned());
                self.listing_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_registry_list(&mut self) {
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
                    Some("Registry backup reader stopped unexpectedly.".to_owned());
                self.registry_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_operation(&mut self) {
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(operation) => {
                self.finish_operation(operation);
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Kudu recovery operation stopped unexpectedly.".to_owned());
                self.history_events.push((
                    "Kudu recovery operation failed".to_owned(),
                    "Kudu Recovery".to_owned(),
                    "The operation worker stopped unexpectedly; record details were omitted."
                        .to_owned(),
                ));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn finish_operation(&mut self, operation: RecoveryOperationResult) {
        match operation {
            RecoveryOperationResult::RestoreEntry(Ok(entry)) => {
                let conflict = entry.status == "conflict";
                self.message_warning = conflict;
                self.message = Some(if conflict {
                    "A newer value was detected. The system setting was left unchanged.".to_owned()
                } else if entry.status == "restored" {
                    "The original system setting was restored and verified.".to_owned()
                } else {
                    format!("Recovery completed with status: {}.", entry.status)
                });
                self.error = None;
                self.history_events.push((
                    if conflict {
                        "Kudu recovery conflict".to_owned()
                    } else {
                        "Kudu recovery restore".to_owned()
                    },
                    "Kudu Recovery".to_owned(),
                    if conflict {
                        "The current value differed from the recorded states; no restore was applied."
                            .to_owned()
                    } else {
                        "A recorded setting was restored; record contents were omitted.".to_owned()
                    },
                ));
                self.offset = 0;
                self.listing = None;
                self.listing_requested = true;
            }
            RecoveryOperationResult::RestoreEntry(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history("Kudu recovery restore failed");
            }
            RecoveryOperationResult::RemoveEntry(Ok(())) => {
                self.message = Some("The recovery record was deleted.".to_owned());
                self.message_warning = false;
                self.error = None;
                self.history_events.push((
                    "Kudu recovery record deleted".to_owned(),
                    "Kudu Recovery".to_owned(),
                    "A recovery record was removed; record identifiers were omitted.".to_owned(),
                ));
                self.offset = 0;
                self.listing = None;
                self.listing_requested = true;
            }
            RecoveryOperationResult::RemoveEntry(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history("Kudu recovery record deletion failed");
            }
            RecoveryOperationResult::RegistryRestore(Ok(result)) => {
                self.message = Some(match result.pre_restore_backup {
                    Some(snapshot) => format!(
                        "The registry backup was restored. A sealed pre-restore snapshot was saved at {snapshot}."
                    ),
                    None => "The registry backup was restored; no pre-restore snapshot was needed."
                        .to_owned(),
                });
                self.message_warning = false;
                self.registry_error = None;
                self.registry_backups = None;
                self.registry_loaded = false;
                self.registry_requested = true;
                self.history_events.push((
                    "Kudu registry backup restored".to_owned(),
                    "Kudu Recovery".to_owned(),
                    "A validated registry backup was restored; backup paths and registry keys were omitted."
                        .to_owned(),
                ));
            }
            RecoveryOperationResult::RegistryRestore(Err(error)) => {
                self.registry_error = Some(error);
                self.push_failure_history("Kudu registry backup restore failed");
            }
            RecoveryOperationResult::RegistryReveal(Ok(())) => {
                self.message = Some("The selected backup was opened in File Explorer.".to_owned());
                self.message_warning = false;
                self.registry_error = None;
            }
            RecoveryOperationResult::RegistryReveal(Err(error)) => {
                self.registry_error = Some(error);
            }
            RecoveryOperationResult::RegistryOpenFolder(Ok(())) => {
                self.message = Some("The registry backup folder was opened.".to_owned());
                self.message_warning = false;
                self.registry_error = None;
            }
            RecoveryOperationResult::RegistryOpenFolder(Err(error)) => {
                self.registry_error = Some(error);
            }
            RecoveryOperationResult::Export(Ok(())) => {
                self.message = Some("Recovery history was exported.".to_owned());
                self.message_warning = false;
                self.error = None;
                self.history_events.push((
                    "Kudu recovery history exported".to_owned(),
                    "Kudu Recovery".to_owned(),
                    "Recovery history was exported to the user-selected destination.".to_owned(),
                ));
            }
            RecoveryOperationResult::Export(Err(error)) => {
                self.error = Some(error);
                self.push_failure_history("Kudu recovery history export failed");
            }
        }
    }

    fn push_failure_history(&mut self, action: &str) {
        self.history_events.push((
            action.to_owned(),
            "Kudu Recovery".to_owned(),
            "The operation failed; record identifiers and provider details were omitted."
                .to_owned(),
        ));
    }

    fn render_registry_backups(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        let is_elevated = self.registry_backup_provider.is_elevated();
        let backups = self.registry_backups.clone();
        crate::material_card(ui, theme, |ui| {
            ui.heading("Sealed registry backups");
            ui.label("Only targeted Kudu backups that pass integrity sealing and registry path validation can be restored. The provider saves a sealed snapshot before restoring.");
            if let Some(error) = &self.registry_error {
                ui.colored_label(app_material::error(), error);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new("Refresh backup list"),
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
                        egui::Button::new("Open backup folder"),
                    )
                    .clicked()
                {
                    self.start_registry_action(None);
                }
            });
            if self.registry_receiver.is_some() || self.registry_requested {
                crate::loading(ui, "Loading registry backups...");
            }
            if let Some(backups) = backups {
                if backups.is_empty() {
                    ui.label("No Kudu registry backups are available.");
                }
                for backup in &backups {
                    self.render_registry_backup(ui, backup, is_elevated, other_operations_busy);
                }
            } else if !self.registry_loaded && self.registry_error.is_none() {
                ui.label("Registry backup inventory will load in the background.");
            }
        });
    }

    fn render_registry_backup(
        &mut self,
        ui: &mut egui::Ui,
        backup: &RegistryBackup,
        is_elevated: bool,
        other_operations_busy: bool,
    ) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(&backup.name);
            ui.small(format!(
                "{} · {} · {} bytes",
                registry_source_label(backup.source),
                backup.modified_at,
                backup.size
            ));
            if backup.restorable
                && ui
                    .add_enabled(
                        !self.busy()
                            && !other_operations_busy
                            && (!backup.requires_admin || is_elevated),
                        egui::Button::new("Restore…"),
                    )
                    .clicked()
            {
                self.registry_restore_confirmation = Some(backup.clone());
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new("Reveal"),
                )
                .clicked()
            {
                self.start_registry_action(Some(backup.name.clone()));
            }
        });
        if !backup.keys.is_empty() {
            ui.monospace(backup.keys.join("\n"));
            if backup.key_count > backup.keys.len() {
                ui.small(format!(
                    "{} additional keys are not shown",
                    backup.key_count - backup.keys.len()
                ));
            }
        }
        if let Some(blocked) = backup.blocked {
            ui.colored_label(app_material::warning(), registry_block_label(blocked));
        }
        if backup.restorable && backup.requires_admin && !is_elevated {
            ui.colored_label(
                app_material::warning(),
                "Restoring this backup requires administrator rights.",
            );
        }
    }

    fn render_recovery_entries(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        ui.separator();
        ui.heading("System change records");
        ui.label("Supported records include registry DWORDs, scheduled tasks, and service settings. Conflicting newer values are preserved.");
        if self.listing_receiver.is_some() || self.listing_requested {
            crate::loading(ui, "Loading recovery records...");
        }
        let Some(listing) = self.listing.clone() else {
            return;
        };
        ui.label(format!(
            "{} records · {} readable on this page · {} unreadable or unverified",
            listing.total,
            listing.entries.len(),
            listing.unreadable_ids.len()
        ));
        if listing.total == 0 {
            ui.label("No Kudu recovery records were found.");
        }
        if !listing.unreadable_ids.is_empty() {
            crate::material_card(ui, theme, |ui| {
                ui.label("These records could not be decrypted or validated. Their identifiers remain visible; they are never removed automatically.");
                for id in &listing.unreadable_ids {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(id);
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new("Delete unreadable record…"),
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
            self.render_entry(ui, theme, entry, other_operations_busy);
        }
        if listing.total > 0 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy && self.offset > 0,
                        egui::Button::new("Previous page"),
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
                ui.label(format!("{from}–{to} / {}", listing.total));
                if ui
                    .add_enabled(
                        !self.busy()
                            && !other_operations_busy
                            && self.offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE) < listing.total,
                        egui::Button::new("Next page"),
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
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&entry.label);
                ui.label(format!(
                    "{} · {}",
                    source_label(&entry.source),
                    status_label(&entry.status)
                ));
            });
            ui.small(format!(
                "Created: {} · Updated: {}",
                entry.created_at, entry.updated_at
            ));
            ui.monospace(target_label(&entry.target));
            ui.columns(2, |columns| {
                render_value(&mut columns[0], "Before", &entry.before);
                render_value(&mut columns[1], "After", &entry.after);
            });
            if let Some(error) = &entry.error {
                ui.colored_label(app_material::error(), error);
            }
            ui.horizontal_wrapped(|ui| {
                if entry.status != "restored"
                    && ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Button::new("Restore setting…"),
                        )
                        .clicked()
                {
                    self.restore_confirmation = Some(entry.clone());
                }
                if entry.status != "pending"
                    && ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Button::new("Delete record…"),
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
    ) {
        if let Some((id, unreadable)) = self.remove_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(if unreadable { "Confirm unreadable record deletion" } else { "Confirm recovery record deletion" })
                .id(egui::Id::new("unified_kudu_recovery_remove_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.monospace(&id);
                        ui.colored_label(app_material::warning(), "Deleting this record permanently removes its restore data. It will not be removed automatically.");
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Confirm deletion")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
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
            egui::Window::new("Confirm system setting recovery")
                .id(egui::Id::new("unified_kudu_recovery_restore_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.label(&entry.label);
                        ui.monospace(target_label(&entry.target));
                        ui.label("The original value is written only if the current value still matches the recorded change. A newer external value is preserved and reported as a conflict.");
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Confirm restore")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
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
            egui::Window::new("Confirm registry backup restore")
                .id(egui::Id::new("unified_registry_backup_restore_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.monospace(&backup.name);
                        ui.label("This writes registry settings from the selected backup. The provider first saves the current state; integrity, format, and path checks must all pass before import.");
                        for key in &backup.keys { ui.monospace(key); }
                        if backup.key_count > backup.keys.len() { ui.small(format!("{} additional keys are not shown", backup.key_count - backup.keys.len())); }
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy && self.registry_backup_provider.is_elevated(), egui::Button::new("Restore and save snapshot")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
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

    fn choose_export_path(&mut self) {
        let destination = rfd::FileDialog::new()
            .set_file_name("kudu-recovery-history.json")
            .add_filter("JSON", &["json"])
            .save_file();
        if let Some(destination) = destination {
            self.start_export(destination);
        }
    }

    fn start_export(&mut self, destination: PathBuf) {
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
                .and_then(|bytes| write_export_atomically(&destination, &bytes));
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

fn write_export_atomically(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    if !destination.is_absolute() {
        return Err("Export path must be absolute.".to_owned());
    }
    let parent = destination
        .parent()
        .ok_or_else(|| "Export destination has no parent directory.".to_owned())?;
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(
                "Export destination must be a regular file, not a link or directory.".to_owned(),
            );
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect export destination: {error}")),
    }
    let file_name = destination
        .file_name()
        .ok_or_else(|| "Export destination has no file name.".to_owned())?
        .to_string_lossy();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("Could not read system time: {error}"))?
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
                .map_err(|error| format!("Could not create temporary export: {error}"))?;
            file.write_all(bytes)
                .map_err(|error| format!("Could not write recovery export: {error}"))?;
            file.sync_all()
                .map_err(|error| format!("Could not sync recovery export: {error}"))?;
            drop(file);
            replace_export_file(&temporary, destination)
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "Could not export recovery history.".to_owned()))
}

#[cfg(windows)]
fn replace_export_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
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
        Err(format!(
            "Could not replace recovery export: {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(windows))]
fn replace_export_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    fs::rename(temporary, destination)
        .map_err(|error| format!("Could not replace recovery export: {error}"))
}

fn render_value(ui: &mut egui::Ui, label: &str, value: &serde_json::Value) {
    ui.label(egui::RichText::new(label).strong());
    let text = if value.is_null() {
        "(not present)".to_owned()
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    };
    ui.add(egui::Label::new(text).wrap());
}

fn target_label(target: &KuduRecoveryTarget) -> String {
    match target {
        KuduRecoveryTarget::RegistryDword { key, name } => format!("{key} / {name}"),
        KuduRecoveryTarget::TaskEnabled { name } => format!("Scheduled task: {name}"),
        KuduRecoveryTarget::ServiceStart { name } => format!("Service: {name}"),
    }
}

fn source_label(source: &str) -> &'static str {
    match source {
        "privacy" => "Privacy settings",
        "services" => "Service manager",
        "registry" => "Registry",
        _ => "Unknown source",
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "pending" => "Pending",
        "ready" => "Ready to restore",
        "restored" => "Restored",
        "failed" => "Operation failed",
        "conflict" => "Conflict",
        _ => "Unknown",
    }
}

fn registry_source_label(source: RegistryBackupSource) -> &'static str {
    match source {
        RegistryBackupSource::Registry => "Registry maintenance",
        RegistryBackupSource::ContextMenu => "Context menu",
        RegistryBackupSource::PrivacyTraces => "Privacy traces",
        RegistryBackupSource::PreRestore => "Pre-restore snapshot",
    }
}

fn registry_block_label(blocked: RegistryBackupBlock) -> &'static str {
    match blocked {
        RegistryBackupBlock::FullExport => "Full-branch export; targeted restore is disabled.",
        RegistryBackupBlock::TooLarge => "Backup exceeds the safe processing size limit.",
        RegistryBackupBlock::Format => "Unsupported file format.",
        RegistryBackupBlock::Deletion => {
            "The backup contains deletion entries that could not be verified safely."
        }
        RegistryBackupBlock::ForbiddenKey => {
            "The backup contains a registry path outside the allowed scope."
        }
        RegistryBackupBlock::Empty => "The backup contains no registry entries.",
        RegistryBackupBlock::Unreadable => "The backup could not be read.",
        RegistryBackupBlock::Unverified => {
            "Integrity seal is missing or does not match; restore is blocked."
        }
        RegistryBackupBlock::ClassesRoot => {
            "HKCR is a merged view and cannot be safely mapped to an original registry branch."
        }
    }
}
