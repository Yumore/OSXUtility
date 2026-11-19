use app_core::kudu_performance_diagnostics::{
    diagnostic_stats, DiagnosticAccessReason, DiagnosticCapabilities, DiagnosticCloudStatus,
    DiagnosticConfidence, DiagnosticMetric, DiagnosticPreview, DiagnosticSession,
    DiagnosticSessionState, DiagnosticSummary,
};
use app_integration::{DiagnosticSessionStore, PerformanceDiagnosticsService};
use app_material::ThemeMode;
use eframe::egui::{self, Pos2, Stroke, Vec2};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::kudu_performance_diagnostics_sampler::{
    start_diagnostic_recording, KuduPerformanceDiagnosticsTask, KuduPerformanceDiagnosticsUpdate,
};

enum PanelMessage {
    History(Result<(usize, Vec<DiagnosticSummary>), String>),
    List(Result<Vec<DiagnosticSummary>, String>),
    Capabilities(Result<DiagnosticCapabilities, String>),
    Session {
        id: String,
        generation: u64,
        result: Result<DiagnosticSession, String>,
    },
    Save {
        id: String,
        result: Result<DiagnosticSession, String>,
    },
    Preview {
        id: String,
        result: Result<DiagnosticPreview, String>,
    },
    Upload {
        id: String,
        result: Result<DiagnosticSession, String>,
    },
    RefreshCloud {
        id: String,
        result: Result<DiagnosticSession, String>,
    },
    DeleteCloud {
        id: String,
        result: Result<(), String>,
    },
    Remove {
        id: String,
        result: Result<(), String>,
    },
    Export(Result<(), String>),
}

pub(crate) struct KuduPerformanceDiagnosticsPanel {
    store: Arc<DiagnosticSessionStore>,
    service: Arc<PerformanceDiagnosticsService>,
    sender: Sender<PanelMessage>,
    receiver: Receiver<PanelMessage>,
    history: Vec<DiagnosticSummary>,
    selected_id: Option<String>,
    session: Option<DiagnosticSession>,
    draft_title: String,
    draft_notes: String,
    draft_pinned: bool,
    duration_seconds: u32,
    include_processes: bool,
    recording_task: Option<KuduPerformanceDiagnosticsTask>,
    recording_duration_ms: u32,
    recording_samples: u32,
    capabilities: Option<DiagnosticCapabilities>,
    preview: Option<DiagnosticPreview>,
    share_processes: bool,
    confirm_exact_preview: bool,
    confirm_cloud_delete: bool,
    confirm_local_remove: bool,
    history_loading: bool,
    history_refresh_pending: bool,
    capabilities_loading: bool,
    capabilities_loaded: bool,
    session_loading: Option<String>,
    session_load_generation: u64,
    saving: bool,
    preparing_preview: bool,
    uploading: bool,
    refreshing_cloud: bool,
    deleting_cloud: bool,
    removing: bool,
    exporting: bool,
    history_loaded: bool,
    error: Option<String>,
    notice: Option<&'static str>,
}

impl KuduPerformanceDiagnosticsPanel {
    pub(crate) fn new(
        store: Arc<DiagnosticSessionStore>,
        service: Arc<PerformanceDiagnosticsService>,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            store,
            service,
            sender,
            receiver,
            history: Vec::new(),
            selected_id: None,
            session: None,
            draft_title: String::new(),
            draft_notes: String::new(),
            draft_pinned: false,
            duration_seconds: 120,
            include_processes: false,
            recording_task: None,
            recording_duration_ms: 0,
            recording_samples: 0,
            capabilities: None,
            preview: None,
            share_processes: false,
            confirm_exact_preview: false,
            confirm_cloud_delete: false,
            confirm_local_remove: false,
            history_loading: false,
            history_refresh_pending: false,
            capabilities_loading: false,
            capabilities_loaded: false,
            session_loading: None,
            session_load_generation: 0,
            saving: false,
            preparing_preview: false,
            uploading: false,
            refreshing_cloud: false,
            deleting_cloud: false,
            removing: false,
            exporting: false,
            history_loaded: false,
            error: None,
            notice: None,
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        self.ensure_loaded();
        self.poll(context, language);
        let text = |key| crate::language::text(language, key);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(text("kudu_diag_title"));
            ui.label(text("kudu_diag_description"));
            ui.add_space(10.0);
            self.show_capabilities(ui, theme, language);
            ui.add_space(8.0);
            self.show_recorder(ui, theme, language);
            ui.add_space(8.0);
            ui.columns(2, |columns| {
                self.show_history(&mut columns[0], theme, language);
                self.show_selected(&mut columns[1], theme, language);
            });
            if let Some(error) = &self.error {
                ui.add_space(8.0);
                crate::material_card(ui, theme, |ui| {
                    ui.colored_label(app_material::error(), text("kudu_diag_error"));
                    ui.small(error);
                });
            }
            if let Some(notice) = self.notice {
                ui.add_space(8.0);
                ui.colored_label(app_material::success(), text(notice));
            }
        });

        if self.has_pending_work() || self.recording_task.is_some() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn ensure_loaded(&mut self) {
        if !self.history_loaded && !self.history_loading {
            self.history_loading = true;
            let store = Arc::clone(&self.store);
            let service = Arc::clone(&self.service);
            let sender = self.sender.clone();
            thread::spawn(move || {
                let result = store
                    .recover_interrupted()
                    .and_then(|recovered| service.list().map(|rows| (recovered, rows)));
                let _ = sender.send(PanelMessage::History(result));
            });
        }
        if !self.capabilities_loaded && !self.capabilities_loading {
            self.load_capabilities();
        }
    }

    fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        while let Ok(message) = self.receiver.try_recv() {
            self.handle_message(message, context);
        }

        let mut updates = Vec::new();
        let mut worker_stopped = false;
        if let Some(task) = self.recording_task.as_ref() {
            loop {
                match task.try_update() {
                    Ok(update) => updates.push(update),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        worker_stopped = true;
                        break;
                    }
                }
            }
        }
        let terminal_update_received = updates.iter().any(|update| {
            matches!(
                update,
                KuduPerformanceDiagnosticsUpdate::Saved { .. }
                    | KuduPerformanceDiagnosticsUpdate::Cancelled { .. }
                    | KuduPerformanceDiagnosticsUpdate::Failed { .. }
            )
        });
        for update in updates {
            self.handle_recorder_update(update, context);
        }
        if worker_stopped && !terminal_update_received {
            self.recording_task = None;
            self.error =
                Some(crate::language::text(language, "kudu_diag_worker_stopped").to_owned());
            self.refresh_history();
        }
    }

    fn handle_message(&mut self, message: PanelMessage, context: &egui::Context) {
        match message {
            PanelMessage::History(result) => {
                self.history_loading = false;
                self.history_loaded = true;
                match result {
                    Ok((recovered, rows)) => {
                        self.history = rows;
                        self.error = None;
                        if recovered > 0 {
                            self.notice = Some("kudu_diag_recovered");
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
                self.run_pending_history_refresh();
                context.request_repaint();
            }
            PanelMessage::List(result) => {
                self.history_loading = false;
                self.history_loaded = true;
                match result {
                    Ok(rows) => {
                        let reload_selected = self
                            .selected_id
                            .as_ref()
                            .filter(|id| {
                                self.recording_task.is_none()
                                    && self.session.as_ref().is_some_and(|session| {
                                        session.state == DiagnosticSessionState::Recording
                                            && rows.iter().any(|row| {
                                                row.id.as_str() == id.as_str()
                                                    && row.state
                                                        != DiagnosticSessionState::Recording
                                            })
                                    })
                            })
                            .cloned();
                        self.history = rows;
                        self.error = None;
                        if let Some(id) = reload_selected {
                            self.load_session(id);
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
                self.run_pending_history_refresh();
                context.request_repaint();
            }
            PanelMessage::Capabilities(result) => {
                self.capabilities_loading = false;
                self.capabilities_loaded = true;
                match result {
                    Ok(capabilities) => {
                        self.capabilities = Some(capabilities);
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                context.request_repaint();
            }
            PanelMessage::Session {
                id,
                generation,
                result,
            } => {
                if generation == self.session_load_generation {
                    if self.session_loading.as_deref() == Some(id.as_str()) {
                        self.session_loading = None;
                    }
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        match result {
                            Ok(session) => self.set_session(session),
                            Err(error) => {
                                self.selected_id = None;
                                self.error = Some(error);
                            }
                        }
                    }
                    context.request_repaint();
                }
            }
            PanelMessage::Save { id, result } => {
                self.saving = false;
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    match result {
                        Ok(session) => {
                            self.set_session(session);
                            self.preview = None;
                            self.notice = Some("kudu_diag_saved");
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                self.refresh_history();
                context.request_repaint();
            }
            PanelMessage::Preview { id, result } => {
                self.preparing_preview = false;
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    match result {
                        Ok(preview) => {
                            self.confirm_exact_preview = false;
                            self.preview = Some(preview);
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                } else if let Ok(preview) = result {
                    let _ = self.service.discard_upload_preview(&preview.token);
                }
                context.request_repaint();
            }
            PanelMessage::Upload { id, result } => {
                self.uploading = false;
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    match result {
                        Ok(session) => {
                            self.set_session(session);
                            self.notice = Some("kudu_diag_uploaded");
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                self.refresh_history();
                context.request_repaint();
            }
            PanelMessage::RefreshCloud { id, result } => {
                self.refreshing_cloud = false;
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    match result {
                        Ok(session) => {
                            self.set_session(session);
                            self.notice = Some("kudu_diag_cloud_refreshed");
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                self.refresh_history();
                context.request_repaint();
            }
            PanelMessage::DeleteCloud { id, result } => {
                self.deleting_cloud = false;
                self.confirm_cloud_delete = false;
                match result {
                    Ok(()) => {
                        self.notice = Some("kudu_diag_cloud_deleted");
                        self.error = None;
                        if self.selected_id.as_deref() == Some(id.as_str()) {
                            self.load_session(id);
                        }
                        self.refresh_history();
                    }
                    Err(error) => self.error = Some(error),
                }
                context.request_repaint();
            }
            PanelMessage::Remove { id, result } => {
                self.removing = false;
                self.confirm_local_remove = false;
                match result {
                    Ok(()) => {
                        if self.selected_id.as_deref() == Some(id.as_str()) {
                            self.selected_id = None;
                            self.session = None;
                            self.session_loading = None;
                            self.session_load_generation =
                                self.session_load_generation.saturating_add(1);
                            self.clear_preview();
                        }
                        self.notice = Some("kudu_diag_removed");
                        self.error = None;
                        self.refresh_history();
                    }
                    Err(error) => self.error = Some(error),
                }
                context.request_repaint();
            }
            PanelMessage::Export(result) => {
                self.exporting = false;
                match result {
                    Ok(()) => {
                        self.notice = Some("kudu_diag_exported");
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                context.request_repaint();
            }
        }
    }

    fn handle_recorder_update(
        &mut self,
        update: KuduPerformanceDiagnosticsUpdate,
        context: &egui::Context,
    ) {
        match update {
            KuduPerformanceDiagnosticsUpdate::Started { record_id } => {
                self.selected_id = Some(record_id.clone());
                self.session = None;
                self.clear_preview();
                self.load_session(record_id);
                self.refresh_history();
            }
            KuduPerformanceDiagnosticsUpdate::Progress {
                duration_ms,
                samples,
                ..
            } => {
                self.recording_duration_ms = duration_ms;
                self.recording_samples = samples;
            }
            KuduPerformanceDiagnosticsUpdate::Saved {
                record_id,
                duration_ms,
                samples,
            } => {
                self.recording_duration_ms = duration_ms;
                self.recording_samples = samples;
                self.recording_task = None;
                self.selected_id = Some(record_id.clone());
                self.notice = Some("kudu_diag_recording_saved");
                self.load_session(record_id);
                self.refresh_history();
            }
            KuduPerformanceDiagnosticsUpdate::Cancelled { .. } => {
                self.recording_task = None;
            }
            KuduPerformanceDiagnosticsUpdate::Failed { message, .. } => {
                self.recording_task = None;
                self.error = Some(message);
                self.refresh_history();
            }
        }
        context.request_repaint();
    }

    fn show_capabilities(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let mut refresh = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(text("kudu_diag_capabilities"));
                if self.capabilities_loading {
                    ui.spinner();
                }
                refresh = ui
                    .add_enabled(
                        !self.capabilities_loading,
                        egui::Button::new(text("kudu_diag_capabilities_refresh")),
                    )
                    .clicked();
            });
            match &self.capabilities {
                Some(capabilities) if capabilities.available => {
                    ui.colored_label(app_material::success(), text("kudu_diag_access_available"));
                    ui.label(
                        text("kudu_diag_required_plan")
                            .replace("{plan}", &capabilities.required_plan),
                    );
                    ui.label(
                        text("kudu_diag_retention")
                            .replace("{days}", &capabilities.retention_days.to_string()),
                    );
                    ui.label(
                        text("kudu_diag_provider").replace("{provider}", &capabilities.provider),
                    );
                }
                Some(capabilities) => {
                    let reason = match capabilities.access_reason {
                        Some(DiagnosticAccessReason::Unlinked) => "kudu_diag_access_unlinked",
                        Some(DiagnosticAccessReason::Subscription) => {
                            "kudu_diag_access_subscription"
                        }
                        Some(DiagnosticAccessReason::Authorization) => {
                            "kudu_diag_access_authorization"
                        }
                        None => "kudu_diag_access_unavailable",
                    };
                    ui.colored_label(app_material::warning(), text(reason));
                }
                None if self.capabilities_loading => {
                    crate::loading(ui, text("kudu_diag_capabilities_loading"));
                }
                None if self.capabilities_loaded => {
                    ui.colored_label(
                        app_material::warning(),
                        text("kudu_diag_capabilities_unavailable"),
                    );
                }
                None => {
                    ui.label(text("kudu_diag_capabilities_loading"));
                }
            }
        });
        if refresh {
            self.load_capabilities();
        }
    }

    fn show_recorder(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let mut start = false;
        let mut stop = false;
        let recording_active = self.recording_task.is_some();
        crate::material_card(ui, theme, |ui| {
            ui.strong(text("kudu_diag_capture"));
            ui.add_enabled_ui(!recording_active, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text("kudu_diag_duration"));
                    egui::ComboBox::from_id_salt("kudu_performance_diagnostics_duration")
                        .selected_text(text(match self.duration_seconds {
                            120 => "kudu_diag_duration_2m",
                            300 => "kudu_diag_duration_5m",
                            _ => "kudu_diag_duration_15m",
                        }))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.duration_seconds,
                                120,
                                text("kudu_diag_duration_2m"),
                            );
                            ui.selectable_value(
                                &mut self.duration_seconds,
                                300,
                                text("kudu_diag_duration_5m"),
                            );
                            ui.selectable_value(
                                &mut self.duration_seconds,
                                900,
                                text("kudu_diag_duration_15m"),
                            );
                        });
                });
                ui.checkbox(
                    &mut self.include_processes,
                    text("kudu_diag_include_processes"),
                );
            });
            ui.small(text("kudu_diag_process_consent"));
            ui.horizontal(|ui| {
                start = ui
                    .add_enabled(
                        self.recording_task.is_none()
                            && !self.capabilities_loading
                            && self
                                .capabilities
                                .as_ref()
                                .is_some_and(|item| item.available),
                        egui::Button::new(text("kudu_diag_start")),
                    )
                    .clicked();
                stop = ui
                    .add_enabled(
                        self.recording_task.is_some(),
                        egui::Button::new(text("kudu_diag_stop")),
                    )
                    .clicked();
                if self.recording_task.is_some() {
                    ui.spinner();
                }
            });
            if self.recording_task.is_some() {
                let total = self.duration_seconds * 1000;
                let progress =
                    (self.recording_duration_ms as f32 / total.max(1) as f32).clamp(0.0, 1.0);
                ui.add(egui::ProgressBar::new(progress).show_percentage());
                ui.label(
                    text("kudu_diag_progress")
                        .replace(
                            "{elapsed}",
                            &(self.recording_duration_ms / 1000).to_string(),
                        )
                        .replace("{total}", &self.duration_seconds.to_string())
                        .replace("{samples}", &self.recording_samples.to_string()),
                );
            }
        });
        if start {
            self.start_recording(language);
        }
        if stop {
            if let Some(task) = self.recording_task.as_ref() {
                task.request_stop();
            }
        }
    }

    fn show_history(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let mut refresh = false;
        let mut selected = None;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(text("kudu_diag_history"));
                if self.history_loading {
                    ui.spinner();
                }
                refresh = ui
                    .add_enabled(
                        !self.history_loading,
                        egui::Button::new(text("kudu_diag_refresh_history")),
                    )
                    .clicked();
            });
            if self.history_loading && self.history.is_empty() {
                crate::loading(ui, text("kudu_diag_history_loading"));
            } else if self.history.is_empty() {
                ui.weak(text("kudu_diag_history_empty"));
            }
            egui::ScrollArea::vertical()
                .id_salt("kudu_diagnostics_history")
                .max_height(520.0)
                .show(ui, |ui| {
                    for summary in &self.history {
                        let state = session_state_key(summary.state);
                        let label = format!(
                            "{}\n{} · {} · {} · {}",
                            if summary.pinned {
                                format!("★ {}", summary.title)
                            } else {
                                summary.title.clone()
                            },
                            summary.started_at,
                            text(state),
                            text("kudu_diag_samples")
                                .replace("{count}", &summary.samples.to_string(),),
                            summary.duration_ms / 1000,
                        );
                        if ui
                            .selectable_label(
                                self.selected_id.as_deref() == Some(summary.id.as_str()),
                                label,
                            )
                            .clicked()
                        {
                            selected = Some(summary.id.clone());
                        }
                    }
                });
        });
        if refresh {
            self.refresh_history();
        }
        if let Some(id) = selected {
            self.select_session(id);
        }
    }

    fn show_selected(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let Some((id, session_state, started_at, duration_seconds, sample_count, system_summary)) =
            self.session.as_ref().map(|session| {
                (
                    session.recording.record_id.clone(),
                    session.state,
                    session.recording.started_at.clone(),
                    session.recording.duration_ms / 1000,
                    session.recording.samples.len(),
                    text("kudu_diag_system_summary")
                        .replace(
                            "{platform}",
                            &platform_label(session.recording.system.platform),
                        )
                        .replace("{cpu}", &session.recording.system.cpu_model)
                        .replace(
                            "{cores}",
                            &session.recording.system.logical_cores.to_string(),
                        )
                        .replace(
                            "{memory}",
                            &format_bytes(session.recording.system.total_memory_bytes),
                        )
                        .replace("{os}", &session.recording.system.os_version),
                )
            })
        else {
            crate::material_card(ui, theme, |ui| {
                ui.strong(text("kudu_diag_session"));
                if self.session_loading.is_some() {
                    crate::loading(ui, text("kudu_diag_session_loading"));
                } else {
                    ui.weak(text("kudu_diag_select_session"));
                }
            });
            return;
        };
        let editable = session_state != DiagnosticSessionState::Recording;
        let cloud_operation_busy = self.cloud_operation_busy();
        let mut save = false;
        let mut export = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(text("kudu_diag_session"));
                ui.label(text(session_state_key(session_state)));
                if self.saving {
                    ui.spinner();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(text("kudu_diag_id"));
                ui.monospace(&id);
            });
            ui.label(
                text("kudu_diag_session_summary")
                    .replace("{started}", &started_at)
                    .replace("{duration}", &duration_seconds.to_string())
                    .replace("{samples}", &sample_count.to_string()),
            );
            ui.label(system_summary);
            ui.separator();
            ui.label(text("kudu_diag_title_field"));
            ui.add_enabled(
                editable && !cloud_operation_busy,
                egui::TextEdit::singleline(&mut self.draft_title).char_limit(120),
            );
            ui.label(text("kudu_diag_notes_field"));
            ui.add_enabled_ui(editable && !cloud_operation_busy, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft_notes)
                        .desired_rows(3)
                        .char_limit(2000),
                );
                ui.checkbox(&mut self.draft_pinned, text("kudu_diag_pin"));
            });
            ui.horizontal_wrapped(|ui| {
                save = ui
                    .add_enabled(
                        editable && !cloud_operation_busy,
                        egui::Button::new(text("kudu_diag_save_details")),
                    )
                    .clicked();
                export = ui
                    .add_enabled(!self.exporting, egui::Button::new(text("kudu_diag_export")))
                    .clicked();
                if self.exporting {
                    ui.spinner();
                }
            });
        });

        ui.add_space(8.0);
        self.show_charts(ui, theme, language);
        ui.add_space(8.0);
        self.show_process_details(ui, theme, language);
        ui.add_space(8.0);
        self.show_report(ui, theme, language);
        ui.add_space(8.0);
        self.show_cloud_actions(ui, theme, language);

        if save {
            if let Some(mut updated) = self.session.clone() {
                updated.title = self.draft_title.clone();
                updated.notes = self.draft_notes.clone();
                updated.pinned = self.draft_pinned;
                self.save_session(updated);
            }
        }
        if export {
            if let Some(recording) = self
                .session
                .as_ref()
                .map(|session| session.recording.clone())
            {
                self.choose_export_path(recording, language);
            }
        }
    }

    fn show_charts(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let Some(session) = &self.session else {
            return;
        };
        let text = |key| crate::language::text(language, key);
        let stats = diagnostic_stats(&session.recording);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(text("kudu_diag_metrics"));
                if let Some(cpu) = stats.cpu_mean {
                    ui.label(text("kudu_diag_cpu_mean").replace("{value}", &format!("{cpu:.1}%")));
                }
                if let Some(memory) = stats.memory_mean {
                    ui.label(
                        text("kudu_diag_memory_mean").replace("{value}", &format!("{memory:.1}%")),
                    );
                }
                ui.label(
                    text("kudu_diag_missing_ticks")
                        .replace("{count}", &stats.missing_ticks.to_string()),
                );
            });
            if session.recording.samples.is_empty() {
                ui.weak(text("kudu_diag_metrics_empty"));
                return;
            }
            ui.columns(2, |columns| {
                show_metric_chart(
                    &mut columns[0],
                    language,
                    &session.recording.samples,
                    "kudu_diag_cpu",
                    "%",
                    Some(100.0),
                    |sample| sample.cpu_percent,
                );
                show_metric_chart(
                    &mut columns[1],
                    language,
                    &session.recording.samples,
                    "kudu_diag_memory",
                    "%",
                    Some(100.0),
                    |sample| sample.memory_percent,
                );
                show_metric_chart(
                    &mut columns[0],
                    language,
                    &session.recording.samples,
                    "kudu_diag_disk_read",
                    "MiB/s",
                    None,
                    |sample| {
                        sample
                            .disk_read_bytes_per_sec
                            .map(|value| value / 1_048_576.0)
                    },
                );
                show_metric_chart(
                    &mut columns[1],
                    language,
                    &session.recording.samples,
                    "kudu_diag_disk_write",
                    "MiB/s",
                    None,
                    |sample| {
                        sample
                            .disk_write_bytes_per_sec
                            .map(|value| value / 1_048_576.0)
                    },
                );
            });
        });
    }

    fn show_report(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let Some(session) = &self.session else {
            return;
        };
        let text = |key| crate::language::text(language, key);
        crate::material_card(ui, theme, |ui| {
            ui.strong(text("kudu_diag_report"));
            match session
                .cloud
                .as_ref()
                .and_then(|cloud| cloud.report.as_ref())
            {
                Some(report) => {
                    ui.label(&report.summary);
                    ui.small(
                        text("kudu_diag_report_version")
                            .replace("{version}", &report.analyzer_version)
                            .replace("{generated}", &report.generated_at),
                    );
                    if report.findings.is_empty() {
                        ui.weak(text("kudu_diag_report_no_findings"));
                    }
                    for finding in &report.findings {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&finding.title);
                            ui.weak(text(confidence_key(finding.confidence)));
                        });
                        ui.label(&finding.observation);
                        ui.small(&finding.interpretation);
                        for step in &finding.next_steps {
                            ui.label(format!("• {step}"));
                        }
                        for evidence in &finding.evidence {
                            ui.weak(
                                text("kudu_diag_evidence")
                                    .replace("{metric}", text(metric_key(evidence.metric)))
                                    .replace("{start}", &(evidence.start_ms / 1000).to_string())
                                    .replace("{end}", &(evidence.end_ms / 1000).to_string()),
                            );
                        }
                    }
                    if !report.limitations.is_empty() {
                        ui.separator();
                        ui.strong(text("kudu_diag_limitations"));
                        for limitation in &report.limitations {
                            ui.label(format!("• {limitation}"));
                        }
                    }
                }
                None => {
                    ui.weak(text("kudu_diag_report_empty"));
                }
            }
        });
    }

    fn show_process_details(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let Some(session) = &self.session else {
            return;
        };
        let text = |key| crate::language::text(language, key);
        let latest_process_sample = session
            .recording
            .samples
            .iter()
            .rev()
            .find(|sample| !sample.processes.is_empty());
        crate::material_card(ui, theme, |ui| {
            ui.strong(text("kudu_diag_process_details"));
            let Some(sample) = latest_process_sample else {
                ui.weak(text("kudu_diag_processes_empty"));
                return;
            };
            egui::Grid::new("kudu_diagnostics_process_table")
                .num_columns(4)
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(text("kudu_diag_pid"));
                    ui.strong(text("kudu_diag_process"));
                    ui.strong(text("kudu_diag_process_cpu"));
                    ui.strong(text("kudu_diag_process_memory"));
                    ui.end_row();
                    for process in &sample.processes {
                        ui.monospace(process.pid.to_string());
                        ui.label(&process.name);
                        ui.label(
                            process
                                .cpu_percent
                                .map(|cpu| format!("{cpu:.1}%"))
                                .unwrap_or_else(|| text("kudu_diag_metric_unavailable").to_owned()),
                        );
                        ui.label(
                            process
                                .memory_bytes
                                .map(format_bytes)
                                .unwrap_or_else(|| text("kudu_diag_metric_unavailable").to_owned()),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    fn show_cloud_actions(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let Some((id, saved, submitted, cloud_status)) = self.session.as_ref().map(|session| {
            (
                session.recording.record_id.clone(),
                session.state != DiagnosticSessionState::Recording,
                session.upload.is_some(),
                session.cloud.as_ref().map(|cloud| cloud.status),
            )
        }) else {
            return;
        };
        let mut prepare = false;
        let mut upload = false;
        let mut refresh = false;
        let mut delete_cloud = false;
        let mut remove = false;
        let mut reset_preview = false;
        let cloud_operation_busy = self.cloud_operation_busy();
        crate::material_card(ui, theme, |ui| {
            ui.strong(text("kudu_diag_cloud"));
            if let Some(status) = cloud_status {
                ui.label(
                    text("kudu_diag_cloud_status")
                        .replace("{status}", text(cloud_status_key(status))),
                );
            }
            ui.add_enabled_ui(saved && !cloud_operation_busy, |ui| {
                let response =
                    ui.checkbox(&mut self.share_processes, text("kudu_diag_share_processes"));
                if response.changed() {
                    reset_preview = true;
                }
            });
            if !submitted {
                ui.label(text("kudu_diag_upload_privacy"));
                prepare = ui
                    .add_enabled(
                        saved && !cloud_operation_busy,
                        egui::Button::new(text("kudu_diag_prepare_preview")),
                    )
                    .clicked();
            }
            if self.preparing_preview || self.uploading || self.refreshing_cloud {
                crate::loading(ui, text("kudu_diag_cloud_loading"));
            }
            if submitted {
                ui.horizontal_wrapped(|ui| {
                    refresh = ui
                        .add_enabled(
                            saved && !cloud_operation_busy,
                            egui::Button::new(text("kudu_diag_refresh_cloud")),
                        )
                        .clicked();
                    if !self.confirm_cloud_delete {
                        delete_cloud = ui
                            .add_enabled(
                                saved && !cloud_operation_busy,
                                egui::Button::new(text("kudu_diag_delete_cloud")),
                            )
                            .clicked();
                    }
                });
            }
            if self.confirm_cloud_delete {
                ui.colored_label(
                    app_material::warning(),
                    text("kudu_diag_confirm_cloud_delete"),
                );
                ui.horizontal(|ui| {
                    ui.add_enabled(
                        !cloud_operation_busy,
                        egui::Checkbox::new(
                            &mut self.confirm_cloud_delete,
                            text("kudu_diag_confirm"),
                        ),
                    );
                    delete_cloud = ui
                        .add_enabled(
                            self.confirm_cloud_delete && !cloud_operation_busy,
                            egui::Button::new(text("kudu_diag_confirm_delete_cloud")),
                        )
                        .clicked();
                    if ui.button(text("kudu_diag_cancel")).clicked() {
                        self.confirm_cloud_delete = false;
                    }
                });
            }
            if !self.confirm_local_remove {
                remove = ui
                    .add_enabled(
                        saved && !cloud_operation_busy,
                        egui::Button::new(text("kudu_diag_remove_local")),
                    )
                    .clicked();
            } else {
                ui.colored_label(
                    app_material::warning(),
                    text("kudu_diag_confirm_local_remove"),
                );
                ui.horizontal(|ui| {
                    ui.add_enabled(
                        !cloud_operation_busy,
                        egui::Checkbox::new(
                            &mut self.confirm_local_remove,
                            text("kudu_diag_confirm"),
                        ),
                    );
                    remove = ui
                        .add_enabled(
                            self.confirm_local_remove && !cloud_operation_busy,
                            egui::Button::new(text("kudu_diag_confirm_remove_local")),
                        )
                        .clicked();
                    if ui.button(text("kudu_diag_cancel")).clicked() {
                        self.confirm_local_remove = false;
                    }
                });
            }

            if let Some(preview) = self.preview.as_mut() {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(text("kudu_diag_preview"));
                    ui.label(
                        text("kudu_diag_preview_bytes")
                            .replace("{bytes}", &preview.bytes.to_string()),
                    );
                    reset_preview = ui
                        .add_enabled(
                            !cloud_operation_busy,
                            egui::Button::new(text("kudu_diag_preview_reset")),
                        )
                        .clicked();
                });
                ui.small(text("kudu_diag_preview_exact"));
                ui.add(
                    egui::TextEdit::multiline(&mut preview.json)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(12)
                        .desired_width(f32::INFINITY)
                        .interactive(false),
                );
                ui.add_enabled(
                    !cloud_operation_busy,
                    egui::Checkbox::new(
                        &mut self.confirm_exact_preview,
                        text("kudu_diag_preview_confirm"),
                    ),
                );
                upload = ui
                    .add_enabled(
                        self.confirm_exact_preview && !cloud_operation_busy,
                        egui::Button::new(text("kudu_diag_upload")),
                    )
                    .clicked();
            }
        });

        if reset_preview {
            self.clear_preview();
        }
        if prepare {
            self.prepare_upload(id.clone());
        }
        if upload {
            self.upload_preview(id.clone());
        }
        if refresh {
            self.refresh_cloud(id.clone());
        }
        if delete_cloud {
            if self.confirm_cloud_delete {
                self.delete_cloud(id.clone());
            } else {
                self.confirm_cloud_delete = true;
            }
        }
        if remove {
            if self.confirm_local_remove {
                self.remove_local(id);
            } else {
                self.confirm_local_remove = true;
            }
        }
    }

    fn start_recording(&mut self, language: crate::language::Language) {
        self.error = None;
        self.notice = None;
        self.clear_preview();
        let service = Arc::clone(&self.service);
        let result = start_diagnostic_recording(
            Arc::clone(&self.store),
            self.duration_seconds,
            self.include_processes,
            crate::language::text(language, "kudu_diag_default_title").to_owned(),
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| {
                        crate::language::text(language, "kudu_diag_authorization_runtime_error")
                            .to_owned()
                    })?;
                let capabilities = runtime.block_on(service.capabilities())?;
                if capabilities.available {
                    Ok(())
                } else {
                    Err(match capabilities.access_reason {
                        Some(DiagnosticAccessReason::Unlinked) => {
                            crate::language::text(language, "kudu_diag_link_account").to_owned()
                        }
                        Some(DiagnosticAccessReason::Subscription) => {
                            crate::language::text(language, "kudu_diag_subscription_required")
                                .to_owned()
                        }
                        Some(DiagnosticAccessReason::Authorization) | None => {
                            crate::language::text(language, "kudu_diag_access_unavailable")
                                .to_owned()
                        }
                    })
                }
            },
        );
        match result {
            Ok(task) => {
                self.recording_task = Some(task);
                self.recording_duration_ms = 0;
                self.recording_samples = 0;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn load_capabilities(&mut self) {
        if self.capabilities_loading {
            return;
        }
        self.capabilities_loading = true;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                service_runtime().and_then(|runtime| runtime.block_on(service.capabilities()));
            let _ = sender.send(PanelMessage::Capabilities(result));
        });
    }

    fn refresh_history(&mut self) {
        if self.history_loading {
            self.history_refresh_pending = true;
            return;
        }
        self.history_loading = true;
        let store = Arc::clone(&self.store);
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = store.recover_interrupted().and_then(|_| service.list());
            let _ = sender.send(PanelMessage::List(result));
        });
    }

    fn run_pending_history_refresh(&mut self) {
        if self.history_refresh_pending {
            self.history_refresh_pending = false;
            self.refresh_history();
        }
    }

    fn select_session(&mut self, id: String) {
        if self.selected_id.as_deref() == Some(id.as_str()) {
            return;
        }
        self.selected_id = Some(id.clone());
        self.session = None;
        self.clear_preview();
        self.error = None;
        self.confirm_cloud_delete = false;
        self.confirm_local_remove = false;
        self.session_loading = Some(id.clone());
        self.load_session(id);
    }

    fn clear_preview(&mut self) {
        if let Some(token) = self.preview.as_ref().map(|preview| preview.token.clone()) {
            let _ = self.service.discard_upload_preview(&token);
        }
        self.preview = None;
        self.confirm_exact_preview = false;
    }

    fn load_session(&mut self, id: String) {
        self.session_load_generation = self.session_load_generation.saturating_add(1);
        let generation = self.session_load_generation;
        self.session_loading = Some(id.clone());
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = service.get(&id);
            let _ = sender.send(PanelMessage::Session {
                id,
                generation,
                result,
            });
        });
    }

    fn set_session(&mut self, session: DiagnosticSession) {
        self.clear_preview();
        self.draft_title = session.title.clone();
        self.draft_notes = session.notes.clone();
        self.draft_pinned = session.pinned;
        self.share_processes = session
            .upload
            .as_ref()
            .is_some_and(|upload| upload.include_processes);
        self.session = Some(session);
        self.confirm_cloud_delete = false;
        self.confirm_local_remove = false;
    }

    fn save_session(&mut self, session: DiagnosticSession) {
        if self.cloud_operation_busy() {
            return;
        }
        self.saving = true;
        self.clear_preview();
        let id = session.recording.record_id.clone();
        let store = Arc::clone(&self.store);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = store.save(&session).map(|()| session);
            let _ = sender.send(PanelMessage::Save { id, result });
        });
    }

    fn prepare_upload(&mut self, id: String) {
        if self.cloud_operation_busy() {
            return;
        }
        self.preparing_preview = true;
        self.clear_preview();
        self.error = None;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        let include_processes = self.share_processes;
        let requested_id = id.clone();
        thread::spawn(move || {
            let result = service.prepare_upload(&requested_id, include_processes);
            let _ = sender.send(PanelMessage::Preview {
                id: requested_id,
                result,
            });
        });
    }

    fn upload_preview(&mut self, id: String) {
        let Some(token) = self.preview.as_ref().map(|preview| preview.token.clone()) else {
            return;
        };
        if self.cloud_operation_busy() {
            return;
        }
        self.preview = None;
        self.confirm_exact_preview = false;
        self.uploading = true;
        self.error = None;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = match service_runtime() {
                Ok(runtime) => runtime.block_on(service.upload(&token)),
                Err(error) => {
                    let _ = service.discard_upload_preview(&token);
                    Err(error)
                }
            };
            let _ = sender.send(PanelMessage::Upload { id, result });
        });
    }

    fn refresh_cloud(&mut self, id: String) {
        if self.cloud_operation_busy() {
            return;
        }
        self.refreshing_cloud = true;
        self.error = None;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                service_runtime().and_then(|runtime| runtime.block_on(service.refresh(&id)));
            let _ = sender.send(PanelMessage::RefreshCloud { id, result });
        });
    }

    fn delete_cloud(&mut self, id: String) {
        if self.cloud_operation_busy() {
            return;
        }
        self.deleting_cloud = true;
        self.error = None;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                service_runtime().and_then(|runtime| runtime.block_on(service.delete_cloud(&id)));
            let _ = sender.send(PanelMessage::DeleteCloud { id, result });
        });
    }

    fn remove_local(&mut self, id: String) {
        if self.cloud_operation_busy() {
            return;
        }
        self.removing = true;
        self.error = None;
        let service = Arc::clone(&self.service);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                service_runtime().and_then(|runtime| runtime.block_on(service.remove(&id)));
            let _ = sender.send(PanelMessage::Remove { id, result });
        });
    }

    fn choose_export_path(
        &mut self,
        recording: app_core::kudu_performance_diagnostics::DiagnosticRecording,
        language: crate::language::Language,
    ) {
        if self.exporting {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("kudu-performance-diagnostic.json")
            .add_filter(
                crate::language::text(language, "kudu_diag_json_filter"),
                &["json"],
            )
            .save_file()
        else {
            return;
        };
        self.exporting = true;
        self.error = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = serde_json::to_vec_pretty(&recording)
                .map_err(|error| error.to_string())
                .and_then(|bytes| std::fs::write(path, bytes).map_err(|error| error.to_string()));
            let _ = sender.send(PanelMessage::Export(result));
        });
    }

    fn has_pending_work(&self) -> bool {
        self.history_loading
            || self.capabilities_loading
            || self.session_loading.is_some()
            || self.saving
            || self.preparing_preview
            || self.uploading
            || self.refreshing_cloud
            || self.deleting_cloud
            || self.removing
            || self.exporting
    }

    fn cloud_operation_busy(&self) -> bool {
        self.saving
            || self.preparing_preview
            || self.uploading
            || self.refreshing_cloud
            || self.deleting_cloud
            || self.removing
    }
}

fn service_runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Could not initialize the Kudu diagnostics runtime.".to_owned())
}

fn session_state_key(state: DiagnosticSessionState) -> &'static str {
    match state {
        DiagnosticSessionState::Recording => "kudu_diag_state_recording",
        DiagnosticSessionState::Saved => "kudu_diag_state_saved",
        DiagnosticSessionState::Interrupted => "kudu_diag_state_interrupted",
    }
}

fn cloud_status_key(status: DiagnosticCloudStatus) -> &'static str {
    match status {
        DiagnosticCloudStatus::Queued => "kudu_diag_cloud_queued",
        DiagnosticCloudStatus::Processing => "kudu_diag_cloud_processing",
        DiagnosticCloudStatus::Complete => "kudu_diag_cloud_complete",
        DiagnosticCloudStatus::Failed => "kudu_diag_cloud_failed",
    }
}

fn confidence_key(confidence: DiagnosticConfidence) -> &'static str {
    match confidence {
        DiagnosticConfidence::Low => "kudu_diag_confidence_low",
        DiagnosticConfidence::Medium => "kudu_diag_confidence_medium",
        DiagnosticConfidence::High => "kudu_diag_confidence_high",
    }
}

fn metric_key(metric: DiagnosticMetric) -> &'static str {
    match metric {
        DiagnosticMetric::CpuPercent => "kudu_diag_metric_cpu",
        DiagnosticMetric::MemoryPercent => "kudu_diag_metric_memory",
        DiagnosticMetric::MemoryUsedBytes => "kudu_diag_metric_memory_used",
        DiagnosticMetric::DiskReadBytesPerSec => "kudu_diag_metric_disk_read",
        DiagnosticMetric::DiskWriteBytesPerSec => "kudu_diag_metric_disk_write",
        DiagnosticMetric::ProcessCpuPercent => "kudu_diag_metric_process_cpu",
        DiagnosticMetric::ProcessMemoryBytes => "kudu_diag_metric_process_memory",
    }
}

fn platform_label(platform: app_core::kudu_performance_diagnostics::DiagnosticPlatform) -> String {
    match platform {
        app_core::kudu_performance_diagnostics::DiagnosticPlatform::Win32 => "Windows".to_owned(),
        app_core::kudu_performance_diagnostics::DiagnosticPlatform::Darwin => "macOS".to_owned(),
        app_core::kudu_performance_diagnostics::DiagnosticPlatform::Linux => "Linux".to_owned(),
    }
}

fn format_bytes(bytes: f64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes / GIB)
    } else {
        format!("{:.0} MiB", bytes / MIB)
    }
}

fn show_metric_chart(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    samples: &[app_core::kudu_performance_diagnostics::DiagnosticSample],
    title_key: &str,
    unit: &str,
    fixed_max: Option<f64>,
    value: impl Fn(&app_core::kudu_performance_diagnostics::DiagnosticSample) -> Option<f64>,
) {
    let values = samples.iter().map(value).collect::<Vec<_>>();
    let maximum = fixed_max.unwrap_or_else(|| {
        values
            .iter()
            .filter_map(|value| *value)
            .fold(0.0_f64, f64::max)
            .max(1.0)
    });
    let latest = values.iter().rev().find_map(|value| *value);
    ui.strong(crate::language::text(language, title_key));
    if let Some(latest) = latest {
        ui.small(format!("{latest:.1} {unit}"));
    } else {
        ui.small(crate::language::text(
            language,
            "kudu_diag_metric_unavailable",
        ));
    }
    let desired_size = Vec2::new(ui.available_width().max(90.0), 56.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let mut previous = None;
    let divisor = values.len().saturating_sub(1).max(1) as f32;
    for (index, value) in values.iter().enumerate() {
        let point = value.map(|value| {
            let x = rect.left() + rect.width() * index as f32 / divisor;
            let normalized = (value / maximum).clamp(0.0, 1.0) as f32;
            let y = rect.bottom() - normalized * rect.height();
            Pos2::new(x, y)
        });
        match (previous, point) {
            (Some(from), Some(to)) => {
                painter.line_segment([from, to], Stroke::new(1.8_f32, app_material::primary()));
            }
            (None, Some(point)) => {
                painter.circle_filled(point, 2.5, app_material::primary());
            }
            _ => {}
        }
        previous = point;
    }
}
