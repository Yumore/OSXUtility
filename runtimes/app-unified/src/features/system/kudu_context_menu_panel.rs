use app_core::cancellation::CancellationToken;
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_context_menu::{
    apply_kudu_context_menu_updates, filter_kudu_context_menu_entries,
    group_kudu_context_menu_entries, kudu_context_menu_base_entries,
    prepare_kudu_context_menu_apply, selected_kudu_context_menu_actions, KuduContextMenuAction,
    KuduContextMenuActionRequest, KuduContextMenuApplyProgress, KuduContextMenuApplyResult,
    KuduContextMenuEntry, KuduContextMenuFilters, KuduContextMenuProvider,
    KuduContextMenuScanProgress, KuduContextMenuScanResult, KuduContextMenuScope,
    KuduContextMenuSource, KuduContextMenuStatus,
};
use eframe::egui;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

type ScanResultReceiver = mpsc::Receiver<Result<KuduContextMenuScanResult, String>>;
type ScanProgressReceiver = mpsc::Receiver<KuduContextMenuScanProgress>;
type ApplyResultReceiver = mpsc::Receiver<Result<KuduContextMenuApplyResult, String>>;
type ApplyProgressReceiver = mpsc::Receiver<KuduContextMenuApplyProgress>;
type SettingsReceiver = mpsc::Receiver<Result<bool, String>>;

pub(super) struct KuduContextMenuPanel {
    provider: Arc<dyn KuduContextMenuProvider>,
    settings: Arc<dyn KuduSettingsProvider>,
    scan: Option<KuduContextMenuScanResult>,
    scan_receiver: Option<ScanResultReceiver>,
    scan_progress_receiver: Option<ScanProgressReceiver>,
    scan_progress: Option<KuduContextMenuScanProgress>,
    scan_cancellation: CancellationToken,
    scan_requested: bool,
    scan_started: bool,
    apply_receiver: Option<ApplyResultReceiver>,
    apply_progress_receiver: Option<ApplyProgressReceiver>,
    apply_progress: Option<KuduContextMenuApplyProgress>,
    apply_cancellation: CancellationToken,
    running_action: Option<KuduContextMenuAction>,
    filters: KuduContextMenuFilters,
    selected_ids: HashSet<String>,
    expanded_groups: HashSet<String>,
    pending_delete: Option<Vec<KuduContextMenuActionRequest>>,
    apply_result: Option<KuduContextMenuApplyResult>,
    error: Option<String>,
    notice_dismissed: bool,
    notice_loaded: bool,
    notice_load_started: bool,
    notice_receiver: Option<SettingsReceiver>,
    notice_save_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    show_errors: bool,
    history_events: Vec<(String, String, String)>,
}

impl KuduContextMenuPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduContextMenuProvider>,
        settings: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        Self {
            provider,
            settings,
            scan: None,
            scan_receiver: None,
            scan_progress_receiver: None,
            scan_progress: None,
            scan_cancellation: CancellationToken::default(),
            scan_requested: false,
            scan_started: false,
            apply_receiver: None,
            apply_progress_receiver: None,
            apply_progress: None,
            apply_cancellation: CancellationToken::default(),
            running_action: None,
            filters: KuduContextMenuFilters::default(),
            selected_ids: HashSet::new(),
            expanded_groups: HashSet::new(),
            pending_delete: None,
            apply_result: None,
            error: None,
            notice_dismissed: false,
            notice_loaded: false,
            notice_load_started: false,
            notice_receiver: None,
            notice_save_receiver: None,
            show_errors: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some() || self.apply_receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn refresh_on_entry(&mut self) {
        self.scan_requested = true;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        if !self.notice_load_started {
            self.load_notice_preference();
        }
        self.poll_notice_preference();
        self.poll_notice_save();
        self.poll_scan();
        self.poll_scan_progress();
        self.poll_apply();
        self.poll_apply_progress();
        if self.scan_requested && !other_operations_busy && !self.busy() {
            self.scan_requested = false;
            self.start_scan();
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
        if !self.scan_started && !self.busy() {
            self.scan_requested = true;
        }
        egui::ScrollArea::vertical()
            .id_salt("unified_windows_context_menu_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading("Windows context menu");
                    ui.label("Review shell extensions installed by applications. Disabling is reversible; deletion removes registry entries and may require reinstalling the source app to undo.");
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    self.render_windows_11_notice(ui);
                    self.render_scan_controls(ui, other_operations_busy);
                    self.render_progress(ui);
                    self.render_apply_result(ui);
                    ui.separator();
                    self.render_entries(ui, theme, other_operations_busy);
                    self.render_admin_prompt(ui, other_operations_busy);
                    self.render_bulk_actions(ui, other_operations_busy);
                    self.render_delete_confirmation(ui, theme, other_operations_busy);
                });
            });
    }

    fn load_notice_preference(&mut self) {
        self.notice_load_started = true;
        let settings = Arc::clone(&self.settings);
        let (sender, receiver) = mpsc::channel();
        self.notice_receiver = Some(receiver);
        thread::spawn(move || {
            let result = settings.read_config().map(|config| {
                config
                    .and_then(|root| {
                        root.pointer("/settings/ui/contextMenuWin11NoticeDismissed")
                            .cloned()
                    })
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
            });
            let _ = sender.send(result);
        });
    }

    fn poll_notice_preference(&mut self) {
        let Some(receiver) = self.notice_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(dismissed)) => {
                self.notice_dismissed = dismissed;
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Context menu settings reader stopped unexpectedly.".to_owned());
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_notice_save(&mut self) {
        let Some(receiver) = self.notice_save_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {
                self.notice_save_receiver = None;
            }
            Ok(Err(error)) => {
                self.error = Some(format!(
                    "Could not save the Windows 11 notice preference: {error}"
                ));
                self.notice_save_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Context menu settings writer stopped unexpectedly.".to_owned());
                self.notice_save_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_scan(&mut self) {
        let Some(receiver) = self.scan_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(scan)) => {
                self.scan = Some(scan);
                self.selected_ids.clear();
                self.expanded_groups.clear();
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
                self.apply_result = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Context menu scan worker stopped unexpectedly.".to_owned());
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_scan_progress(&mut self) {
        if let Some(receiver) = &self.scan_progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                self.scan_progress = Some(progress);
            }
        }
    }

    fn poll_apply(&mut self) {
        let Some(receiver) = self.apply_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                if let Some(scan) = &mut self.scan {
                    apply_kudu_context_menu_updates(scan, &result);
                }
                for update in &result.updates {
                    self.selected_ids.remove(&update.entry_id);
                }
                let action = self.running_action.take();
                self.history_events.push((
                    format!("Windows context menu {}", action_label(action)),
                    "Windows Context Menu".to_owned(),
                    format!(
                        "{} succeeded; {} failed{}.",
                        result.succeeded,
                        result.failed,
                        if result.cancelled { "; cancelled" } else { "" }
                    ),
                ));
                self.apply_result = Some(result);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.running_action = None;
                self.history_events.push((
                    "Windows context menu operation failed".to_owned(),
                    "Windows Context Menu".to_owned(),
                    "Operation failed; see the page for details.".to_owned(),
                ));
                self.error = Some(error);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.running_action = None;
                self.history_events.push((
                    "Windows context menu operation failed".to_owned(),
                    "Windows Context Menu".to_owned(),
                    "The operation worker stopped unexpectedly.".to_owned(),
                ));
                self.error = Some("Context menu operation worker stopped unexpectedly.".to_owned());
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_apply_progress(&mut self) {
        if let Some(receiver) = &self.apply_progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                self.apply_progress = Some(progress);
            }
        }
    }

    fn start_scan(&mut self) {
        if self.busy() {
            return;
        }
        self.scan_started = true;
        self.scan = None;
        self.selected_ids.clear();
        self.pending_delete = None;
        self.apply_result = None;
        self.error = None;
        self.scan_progress = None;
        self.scan_cancellation = CancellationToken::default();
        let cancellation = self.scan_cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan(&cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = result_sender.send(result);
        });
        self.scan_receiver = Some(result_receiver);
        self.scan_progress_receiver = Some(progress_receiver);
    }

    fn cancel_scan(&mut self) {
        self.scan_cancellation.cancel();
    }

    fn begin_apply(&mut self, actions: Vec<KuduContextMenuActionRequest>, delete_confirmed: bool) {
        if self.busy() {
            return;
        }
        let Some(scan) = &self.scan else {
            return;
        };
        let request = match prepare_kudu_context_menu_apply(scan, &actions, delete_confirmed) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        self.running_action = request.actions.first().map(|request| request.action);
        self.error = None;
        self.apply_result = None;
        self.apply_progress = None;
        self.apply_cancellation = CancellationToken::default();
        let cancellation = self.apply_cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.apply(&request, &cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = result_sender.send(result);
        });
        self.apply_receiver = Some(result_receiver);
        self.apply_progress_receiver = Some(progress_receiver);
    }

    fn request_action(&mut self, actions: Vec<KuduContextMenuActionRequest>) {
        if actions
            .iter()
            .any(|action| action.action == KuduContextMenuAction::Delete)
        {
            self.pending_delete = Some(actions);
        } else {
            self.begin_apply(actions, false);
        }
    }

    fn render_windows_11_notice(&mut self, ui: &mut egui::Ui) {
        if self.notice_dismissed || !self.notice_loaded {
            return;
        }
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.strong("Windows 11 note");
                    ui.label("Classic context menu extensions appear under Show more options (Shift+F10) on Windows 11.");
                });
                if ui.button("Got it").clicked() {
                    self.notice_dismissed = true;
                    let settings = Arc::clone(&self.settings);
                    let (sender, receiver) = mpsc::channel();
                    thread::spawn(move || {
                        let result = settings
                            .update_setting("ui.contextMenuWin11NoticeDismissed", Value::Bool(true))
                            .map(|_| ());
                        let _ = sender.send(result);
                    });
                    self.notice_save_receiver = Some(receiver);
                }
            });
        });
        ui.add_space(8.0);
    }

    fn render_scan_controls(&mut self, ui: &mut egui::Ui, other_operations_busy: bool) {
        ui.horizontal_wrapped(|ui| {
            let label = if self.scan.is_some() {
                "Rescan"
            } else {
                "Scan"
            };
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(label),
                )
                .clicked()
            {
                self.start_scan();
            }
            if self.scan_receiver.is_some() && ui.button("Cancel scan").clicked() {
                self.cancel_scan();
            }
            if let Some(scan) = &self.scan {
                ui.small(format!(
                    "{} scanned · {} ms",
                    scan.scanned, scan.scan_duration_ms
                ));
            }
        });
        if let Some(scan) = &self.scan {
            if scan.cancelled {
                ui.colored_label(app_material::error(), "Scan was cancelled. Partial results are read-only; rescan before making changes.");
            }
        } else if self.scan_receiver.is_some() {
            crate::loading(ui, "Scanning context menu entries...");
        } else if !self.scan_started {
            ui.label("Run a scan to review installed context menu extensions.");
        }
    }

    fn render_progress(&self, ui: &mut egui::Ui) {
        if let Some(progress) = &self.scan_progress {
            ui.add(
                egui::ProgressBar::new(progress_ratio(progress.current, progress.total)).text(
                    format!(
                        "Scanning {} / {} · {}",
                        progress.current, progress.total, progress.current_label
                    ),
                ),
            );
        }
        if let Some(progress) = &self.apply_progress {
            ui.add(
                egui::ProgressBar::new(progress_ratio(progress.current, progress.total)).text(
                    format!(
                        "Updating {} / {} · {}",
                        progress.current, progress.total, progress.current_label
                    ),
                ),
            );
        }
    }

    fn render_apply_result(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.apply_result.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} updated · {} failed",
                result.succeeded, result.failed
            ));
            if result.failed > 0
                && ui
                    .button(if self.show_errors {
                        "Hide failure details"
                    } else {
                        "Show failure details"
                    })
                    .clicked()
            {
                self.show_errors = !self.show_errors;
            }
        });
        if self.show_errors {
            for error in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    format!("{}: {}", error.display_name, error.reason),
                );
            }
        }
    }

    fn render_entries(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        let Some(scan) = &self.scan else {
            return;
        };
        let base_entries = kudu_context_menu_base_entries(&scan.entries);
        self.render_filters(ui, &base_entries);
        let visible = filter_kudu_context_menu_entries(&base_entries, &self.filters);
        if visible.is_empty() {
            ui.label("No context menu entries match these filters.");
            return;
        }
        let groups = group_kudu_context_menu_entries(&visible);
        for group in groups {
            let group_id = format!("binary:{}", group.binary);
            let expanded = self.expanded_groups.contains(&group_id);
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut selected = !group.entries.is_empty()
                        && group
                            .entries
                            .iter()
                            .all(|entry| self.selected_ids.contains(&entry.id));
                    if ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Checkbox::new(&mut selected, ""),
                        )
                        .changed()
                    {
                        for entry in &group.entries {
                            if selected {
                                self.selected_ids.insert(entry.id.clone());
                            } else {
                                self.selected_ids.remove(&entry.id);
                            }
                        }
                    }
                    ui.strong(&group.binary);
                    ui.small(format!("{} entries", group.entries.len()));
                    if ui
                        .button(if expanded { "Collapse" } else { "Expand" })
                        .clicked()
                    {
                        if expanded {
                            self.expanded_groups.remove(&group_id);
                        } else {
                            self.expanded_groups.insert(group_id.clone());
                        }
                    }
                });
                if expanded {
                    ui.separator();
                    for entry in &group.entries {
                        self.render_entry(ui, entry, other_operations_busy);
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn render_filters(&mut self, ui: &mut egui::Ui, entries: &[KuduContextMenuEntry]) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filters.search)
                    .desired_width(240.0)
                    .hint_text("Search name, command, or DLL"),
            );
            egui::ComboBox::from_id_salt("unified_context_menu_scope")
                .selected_text(
                    self.filters
                        .scope
                        .map(context_scope_label)
                        .unwrap_or("All scopes"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filters.scope, None, "All scopes");
                    for scope in available_scopes(entries) {
                        ui.selectable_value(
                            &mut self.filters.scope,
                            Some(scope),
                            context_scope_label(scope),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_context_menu_source")
                .selected_text(
                    self.filters
                        .source
                        .map(KuduContextMenuSource::as_str)
                        .unwrap_or("All sources"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filters.source, None, "All sources");
                    for source in available_sources(entries) {
                        ui.selectable_value(
                            &mut self.filters.source,
                            Some(source),
                            source.as_str(),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_context_menu_status")
                .selected_text(
                    self.filters
                        .status
                        .map(context_status_label)
                        .unwrap_or("All statuses"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filters.status, None, "All statuses");
                    ui.selectable_value(
                        &mut self.filters.status,
                        Some(KuduContextMenuStatus::Enabled),
                        "Enabled",
                    );
                    ui.selectable_value(
                        &mut self.filters.status,
                        Some(KuduContextMenuStatus::Disabled),
                        "Disabled",
                    );
                });
        });
    }

    fn render_entry(
        &mut self,
        ui: &mut egui::Ui,
        entry: &KuduContextMenuEntry,
        other_operations_busy: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            let mut selected = self.selected_ids.contains(&entry.id);
            if ui
                .add_enabled(
                    !entry.protected && !self.busy() && !other_operations_busy,
                    egui::Checkbox::new(&mut selected, ""),
                )
                .changed()
            {
                if selected {
                    self.selected_ids.insert(entry.id.clone());
                } else {
                    self.selected_ids.remove(&entry.id);
                }
            }
            ui.strong(&entry.display_name);
            ui.small(context_scope_label(entry.scope));
            if entry.kind == app_core::kudu_context_menu::KuduContextMenuKind::Handler {
                ui.small("Handler");
            }
            if entry.requires_admin {
                ui.colored_label(app_material::warning(), "Administrator");
            }
            ui.small(context_status_label(entry.status));
            ui.small(entry.source.as_str());
            let detail = entry
                .command
                .as_deref()
                .or(entry.dll_path.as_deref())
                .or(entry.clsid.as_deref())
                .unwrap_or(&entry.key_path);
            ui.label(egui::RichText::new(detail).monospace().small().weak());
            if !entry.protected {
                let action = if entry.status == KuduContextMenuStatus::Enabled {
                    KuduContextMenuAction::Disable
                } else {
                    KuduContextMenuAction::Enable
                };
                let action_label = match action {
                    KuduContextMenuAction::Disable => "Disable",
                    KuduContextMenuAction::Enable => "Enable",
                    KuduContextMenuAction::Delete => "Delete",
                };
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(action_label),
                    )
                    .clicked()
                {
                    self.request_action(vec![KuduContextMenuActionRequest {
                        entry_id: entry.id.clone(),
                        action,
                    }]);
                }
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new("Delete…"),
                    )
                    .clicked()
                {
                    self.request_action(vec![KuduContextMenuActionRequest {
                        entry_id: entry.id.clone(),
                        action: KuduContextMenuAction::Delete,
                    }]);
                }
            }
        });
        ui.separator();
    }

    fn render_admin_prompt(&mut self, ui: &mut egui::Ui, other_operations_busy: bool) {
        if self.selected_ids.is_empty() || self.provider.is_elevated() {
            return;
        }
        let needs_admin = self.scan.as_ref().is_some_and(|scan| {
            scan.entries.iter().any(|entry| {
                self.selected_ids.contains(&entry.id) && entry.requires_admin && !entry.protected
            })
        });
        if !needs_admin {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                app_material::warning(),
                "Some selected entries require administrator rights.",
            );
            if ui
                .add_enabled(
                    !other_operations_busy && !self.busy(),
                    egui::Button::new("Relaunch as administrator"),
                )
                .clicked()
            {
                if let Err(error) = self.provider.relaunch_as_admin() {
                    self.error = Some(error);
                }
            }
        });
    }

    fn render_bulk_actions(&mut self, ui: &mut egui::Ui, other_operations_busy: bool) {
        let count = self.selected_ids.len();
        if count == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{count} selected"));
            for (label, action) in [
                ("Disable selected", KuduContextMenuAction::Disable),
                ("Enable selected", KuduContextMenuAction::Enable),
                ("Delete selected…", KuduContextMenuAction::Delete),
            ] {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    let Some(scan) = &self.scan else {
                        return;
                    };
                    let actions = selected_kudu_context_menu_actions(
                        &scan.entries,
                        &self.selected_ids,
                        action,
                    );
                    self.request_action(actions);
                }
            }
        });
    }

    fn render_delete_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        let Some(requests) = self.pending_delete.as_ref() else {
            return;
        };
        let count = requests.len();
        egui::Window::new("Confirm context menu deletion")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.colored_label(app_material::error(), format!("This permanently deletes {count} registry entries. Reinstalling the source app or importing a registry backup may be the only way to restore them."));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!other_operations_busy && !self.busy(), egui::Button::new("Confirm deletion")).clicked() {
                            if let Some(actions) = self.pending_delete.take() { self.begin_apply(actions, true); }
                        }
                        if ui.button("Cancel").clicked() { self.pending_delete = None; }
                    });
                });
            });
    }
}

fn progress_ratio(current: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        (current as f32 / total as f32).clamp(0.0, 1.0)
    }
}

fn action_label(action: Option<KuduContextMenuAction>) -> &'static str {
    match action {
        Some(KuduContextMenuAction::Disable) => "disable",
        Some(KuduContextMenuAction::Enable) => "enable",
        Some(KuduContextMenuAction::Delete) => "delete",
        None => "update",
    }
}

fn available_scopes(entries: &[KuduContextMenuEntry]) -> Vec<KuduContextMenuScope> {
    let mut scopes = entries.iter().map(|entry| entry.scope).collect::<Vec<_>>();
    scopes.sort_by_key(|scope| context_scope_label(*scope));
    scopes.dedup();
    scopes
}

fn context_scope_label(scope: KuduContextMenuScope) -> &'static str {
    match scope {
        KuduContextMenuScope::AllFiles => "All files",
        KuduContextMenuScope::Directory => "Directories",
        KuduContextMenuScope::DirectoryBackground => "Directory background",
        KuduContextMenuScope::Folder => "Folders",
        KuduContextMenuScope::Drive => "Drives",
        KuduContextMenuScope::AllFilesystemObjects => "Filesystem objects",
        KuduContextMenuScope::ProgId => "File types",
    }
}

fn context_status_label(status: KuduContextMenuStatus) -> &'static str {
    match status {
        KuduContextMenuStatus::Enabled => "Enabled",
        KuduContextMenuStatus::Disabled => "Disabled",
    }
}

fn available_sources(entries: &[KuduContextMenuEntry]) -> Vec<KuduContextMenuSource> {
    let mut sources = entries.iter().map(|entry| entry.source).collect::<Vec<_>>();
    sources.sort_by_key(|source| source.as_str());
    sources.dedup();
    sources
}
