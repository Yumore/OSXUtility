use app_core::cancellation::CancellationToken;
use app_core::kudu_storage_history::{
    KuduStorageHistoryProvider, StorageCaptureProgress, StorageCaptureResult,
    StorageComparisonPage, StorageHistoryList, StorageSnapshotStatus,
};
use app_material::ThemeMode;
use eframe::egui::{self, ComboBox, ProgressBar};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PAGE_SIZE: usize = 50;

type ListResult = Result<StorageHistoryList, String>;
type CaptureResult = Result<StorageCaptureResult, String>;
type CompareResult = Result<StorageComparisonPage, String>;
type ActionResult = Result<String, String>;

pub(super) struct StorageHistoryEvent {
    pub(super) action: String,
    pub(super) target: String,
    pub(super) detail: String,
}

/// Owns the storage-history UI state and its asynchronous provider interactions.
///
/// The host must poll this panel every UI tick, including while it is
/// hidden, to preserve daily capture scheduling and completion handling.
pub(super) struct KuduStorageHistoryPanel {
    provider: Arc<dyn KuduStorageHistoryProvider>,
    scope: String,
    daily: bool,
    growth_gib: String,
    free_percent: String,
    offset: usize,
    list: Option<StorageHistoryList>,
    list_receiver: Option<mpsc::Receiver<ListResult>>,
    loading: bool,
    daily_receiver: Option<mpsc::Receiver<Result<Option<StorageCaptureResult>, String>>>,
    daily_running: bool,
    last_daily_check: Instant,
    capture_receiver: Option<mpsc::Receiver<CaptureResult>>,
    capture_cancellation: CancellationToken,
    capture_progress: Arc<Mutex<Option<StorageCaptureProgress>>>,
    capture_running: bool,
    action_receiver: Option<mpsc::Receiver<ActionResult>>,
    action_running: bool,
    action_label: Option<&'static str>,
    action_message: Option<String>,
    error: Option<String>,
    before: String,
    after: String,
    comparison: Option<StorageComparisonPage>,
    compare_receiver: Option<mpsc::Receiver<CompareResult>>,
    compare_running: bool,
    compare_offset: usize,
    delete_target: Option<(String, bool)>,
    delete_confirmed: bool,
    history_events: Vec<StorageHistoryEvent>,
    entry_refresh_started: bool,
}

impl KuduStorageHistoryPanel {
    pub(super) fn new(provider: Arc<dyn KuduStorageHistoryProvider>) -> Self {
        Self {
            provider,
            scope: String::new(),
            daily: false,
            growth_gib: String::new(),
            free_percent: String::new(),
            offset: 0,
            list: None,
            list_receiver: None,
            loading: false,
            daily_receiver: None,
            daily_running: false,
            last_daily_check: Instant::now(),
            capture_receiver: None,
            capture_cancellation: CancellationToken::default(),
            capture_progress: Arc::new(Mutex::new(None)),
            capture_running: false,
            action_receiver: None,
            action_running: false,
            action_label: None,
            action_message: None,
            error: None,
            before: String::new(),
            after: String::new(),
            comparison: None,
            compare_receiver: None,
            compare_running: false,
            compare_offset: 0,
            delete_target: None,
            delete_confirmed: false,
            history_events: Vec::new(),
            entry_refresh_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.loading
            || self.daily_running
            || self.capture_running
            || self.action_running
            || self.compare_running
    }

    pub(super) fn take_history_events(&mut self) -> Vec<StorageHistoryEvent> {
        std::mem::take(&mut self.history_events)
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_list();
        }
    }

    /// Polls asynchronous operations and runs the idle daily-capture check.
    /// Call this even when the panel is not currently visible.
    pub(super) fn poll(
        &mut self,
        context: &egui::Context,
        globally_busy: bool,
        language: crate::language::Language,
    ) {
        self.poll_list(context);
        self.poll_daily(context, language);
        self.poll_capture(context, language);
        self.poll_action(context, language);
        self.poll_compare(context, language);

        self.start_daily_check(globally_busy);
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        globally_busy: bool,
    ) {
        if !self.entry_refresh_started && !globally_busy && !self.is_busy() {
            self.entry_refresh_started = true;
            self.refresh_on_entry();
        }
        self.show_contents(ui, theme, language, globally_busy);
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        globally_busy: bool,
    ) {
        let busy = globally_busy || self.is_busy();

        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(
                language,
                "storage_history_description",
            ));
        });

        let scopes = self
            .list
            .as_ref()
            .map(|list| list.scopes.clone())
            .unwrap_or_default();
        let selected_scope = scopes
            .iter()
            .find(|scope| scope.id == self.scope)
            .map(|scope| scope.name.as_str())
            .unwrap_or(crate::language::text(
                language,
                "storage_history_select_folder",
            ));
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "storage_history_tracked_folder",
                ));
                ui.add_enabled_ui(!busy, |ui| {
                    ComboBox::from_id_salt("kudu_storage_history_scope")
                        .width(260.0)
                        .selected_text(selected_scope)
                        .show_ui(ui, |ui| {
                            for scope in &scopes {
                                if ui
                                    .selectable_value(
                                        &mut self.scope,
                                        scope.id.clone(),
                                        &scope.name,
                                    )
                                    .changed()
                                {
                                    self.offset = 0;
                                    self.before.clear();
                                    self.after.clear();
                                    self.comparison = None;
                                    self.start_list();
                                }
                            }
                        });
                });
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_add_folder",
                        )),
                    )
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        let path = path.to_string_lossy().into_owned();
                        self.start_action(
                            "storage_history_action_add_folder",
                            globally_busy,
                            move |provider| {
                                provider
                                    .add_scope(&path)?
                                    .ok_or_else(|| "No folder was added.".to_owned())?;
                                Ok("Tracked folder added or updated.".to_owned())
                            },
                        );
                    }
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_refresh",
                        )),
                    )
                    .clicked()
                {
                    self.start_list();
                }
                if ui
                    .add_enabled(
                        !busy && !self.scope.is_empty(),
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_capture_now",
                        )),
                    )
                    .clicked()
                {
                    self.start_capture(globally_busy);
                }
                if ui
                    .add_enabled(
                        self.capture_running,
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_cancel_capture",
                        )),
                    )
                    .clicked()
                {
                    self.provider.cancel_capture();
                    self.capture_cancellation.cancel();
                }
            });
        });

        if self.loading {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(language, "storage_history_loading"));
                });
            });
        }
        if self.capture_running {
            let progress = self
                .capture_progress
                .lock()
                .ok()
                .and_then(|value| value.clone());
            if let Some(progress) = progress {
                crate::material_card(ui, theme, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.strong(crate::language::text(language, "storage_history_capturing"));
                        ui.label(storage_history_text(
                            language,
                            "storage_history_capture_progress",
                            &[
                                ("directories", progress.directories_scanned.to_string()),
                                ("files", progress.files_counted.to_string()),
                                ("bytes", format_storage_bytes(progress.bytes_counted)),
                                ("skipped", progress.skipped.to_string()),
                                ("errors", progress.errors.to_string()),
                            ],
                        ));
                    });
                    ui.weak(&progress.current_path);
                });
            }
        }
        if self.daily_running {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "storage_history_checking_daily",
                    ));
                });
            });
        }
        if self.action_running {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "{}…",
                        crate::language::text(
                            language,
                            self.action_label
                                .unwrap_or("storage_history_action_updating"),
                        )
                    ));
                });
            });
        }
        if self.compare_running {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(language, "storage_history_comparing"));
                });
            });
        }

        if !self.scope.is_empty() {
            crate::material_card(ui, theme, |ui| {
                if self.provider.daily_capture_supported() {
                    ui.checkbox(
                        &mut self.daily,
                        crate::language::text(language, "storage_history_daily_toggle"),
                    );
                } else {
                    ui.label(crate::language::text(
                        language,
                        "storage_history_daily_unavailable",
                    ));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::language::text(
                        language,
                        "storage_history_growth_alert",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.growth_gib)
                            .desired_width(100.0)
                            .hint_text(crate::language::text(language, "storage_history_disabled")),
                    );
                    ui.label(crate::language::text(
                        language,
                        "storage_history_free_alert",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.free_percent)
                            .desired_width(80.0)
                            .hint_text(crate::language::text(language, "storage_history_disabled")),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "storage_history_save_settings",
                            )),
                        )
                        .clicked()
                    {
                        let growth = parse_growth_alert(&self.growth_gib);
                        let free = parse_free_alert(&self.free_percent);
                        match (growth, free) {
                            (Ok(growth), Ok(free)) => {
                                let id = self.scope.clone();
                                let daily = self.daily && self.provider.daily_capture_supported();
                                self.start_action(
                                    "storage_history_action_save_settings",
                                    globally_busy,
                                    move |provider| {
                                        provider
                                            .configure_scope(&id, daily, growth, free)
                                            .map(|_| "Tracking settings saved.".to_owned())
                                    },
                                );
                            }
                            (Err(error), _) | (_, Err(error)) => self.error = Some(error),
                        }
                    }
                });
            });
        }

        if let Some(error) = &self.error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::error(),
                    localized_storage_history_message(language, error),
                );
            });
        }
        if let Some(message) = &self.action_message {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::success(),
                    localized_storage_history_message(language, message),
                );
            });
        }

        if let Some(list) = self.list.clone() {
            crate::material_card(ui, theme, |ui| {
                self.show_snapshots(ui, list, language, globally_busy);
            });
        }
        self.show_delete_confirmation(ui, theme, language, globally_busy);
    }

    fn show_snapshots(
        &mut self,
        ui: &mut egui::Ui,
        list: StorageHistoryList,
        language: crate::language::Language,
        globally_busy: bool,
    ) {
        let busy = globally_busy || self.is_busy();
        if !self.scope.is_empty() {
            if let Some(projection) = &list.projection {
                ui.label(storage_history_text(
                    language,
                    "storage_history_runway_estimate",
                    &[
                        ("days", format!("{:.0}", projection.days_remaining)),
                        ("samples", projection.observations.to_string()),
                        (
                            "growth",
                            format!("{:.2}", projection.bytes_per_day / 1_048_576.0),
                        ),
                        ("r_squared", format!("{:.2}", projection.r_squared)),
                    ],
                ));
            } else {
                ui.label(crate::language::text(
                    language,
                    "storage_history_runway_unavailable",
                ));
            }
        }
        let maximum = list
            .snapshots
            .iter()
            .map(|snapshot| snapshot.total_bytes)
            .max()
            .unwrap_or(1)
            .max(1);
        for snapshot in &list.snapshots {
            let status_key = match snapshot.status {
                StorageSnapshotStatus::Complete => "storage_history_status_complete",
                StorageSnapshotStatus::Partial => "storage_history_status_partial",
                StorageSnapshotStatus::Cancelled => "storage_history_status_cancelled",
                StorageSnapshotStatus::Unavailable => "storage_history_status_unavailable",
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(storage_history_text(
                    language,
                    "storage_history_snapshot_summary",
                    &[
                        ("created", snapshot.created_at.clone()),
                        (
                            "status",
                            crate::language::text(language, status_key).to_owned(),
                        ),
                        (
                            "total",
                            format!("{:.2}", snapshot.total_bytes as f64 / 1_073_741_824.0),
                        ),
                        (
                            "free",
                            snapshot
                                .volume_free
                                .map(|bytes| format!("{:.2} GiB", bytes as f64 / 1_073_741_824.0))
                                .unwrap_or_else(|| {
                                    crate::language::text(language, "storage_history_unknown")
                                        .to_owned()
                                }),
                        ),
                    ],
                ));
                ui.add(
                    ProgressBar::new(snapshot.total_bytes as f32 / maximum as f32)
                        .desired_width(90.0),
                );
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            if self.before == snapshot.id {
                                "storage_history_before_selected"
                            } else {
                                "storage_history_before"
                            },
                        )),
                    )
                    .clicked()
                {
                    self.before = snapshot.id.clone();
                    self.comparison = None;
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            if self.after == snapshot.id {
                                "storage_history_after_selected"
                            } else {
                                "storage_history_after"
                            },
                        )),
                    )
                    .clicked()
                {
                    self.after = snapshot.id.clone();
                    self.comparison = None;
                }
                if ui
                    .small_button(crate::language::text(
                        language,
                        "storage_history_export_json",
                    ))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("kudu-storage-snapshot.json")
                        .save_file()
                    {
                        let id = snapshot.id.clone();
                        let destination = path.to_string_lossy().into_owned();
                        self.start_action(
                            "storage_history_action_export_snapshot",
                            globally_busy,
                            move |provider| {
                                provider
                                    .export(&id, &destination)
                                    .map(|_| "Storage snapshot exported.".to_owned())
                            },
                        );
                    }
                }
                if ui
                    .small_button(crate::language::text(
                        language,
                        "storage_history_delete_snapshot",
                    ))
                    .clicked()
                {
                    self.delete_target = Some((snapshot.id.clone(), false));
                    self.delete_confirmed = false;
                }
            });
            if let Some(reason) = &snapshot.reason {
                ui.weak(reason);
            }
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy && self.offset > 0,
                    egui::Button::new(crate::language::text(language, "storage_history_previous")),
                )
                .clicked()
            {
                self.offset = self.offset.saturating_sub(PAGE_SIZE);
                self.start_list();
            }
            if list.total > 0 {
                ui.label(storage_history_text(
                    language,
                    "storage_history_page_summary",
                    &[
                        ("start", (self.offset + 1).to_string()),
                        ("end", (self.offset + PAGE_SIZE).min(list.total).to_string()),
                        ("total", list.total.to_string()),
                    ],
                ));
            }
            if ui
                .add_enabled(
                    !busy && self.offset + PAGE_SIZE < list.total,
                    egui::Button::new(crate::language::text(language, "storage_history_next")),
                )
                .clicked()
            {
                self.offset += PAGE_SIZE;
                self.start_list();
            }
            if ui
                .small_button(crate::language::text(
                    language,
                    "storage_history_delete_folder",
                ))
                .clicked()
                && !self.scope.is_empty()
            {
                self.delete_target = Some((self.scope.clone(), true));
                self.delete_confirmed = false;
            }
        });

        ui.horizontal(|ui| {
            ui.label(crate::language::text(
                language,
                "storage_history_compare_label",
            ));
            ui.label(if self.before.is_empty() {
                crate::language::text(language, "storage_history_not_selected")
            } else {
                crate::language::text(language, "storage_history_before_selected_text")
            });
            ui.label("→");
            ui.label(if self.after.is_empty() {
                crate::language::text(language, "storage_history_not_selected")
            } else {
                crate::language::text(language, "storage_history_after_selected_text")
            });
            if ui
                .add_enabled(
                    !busy && !self.before.is_empty() && !self.after.is_empty(),
                    egui::Button::new(crate::language::text(language, "storage_history_compare")),
                )
                .clicked()
            {
                self.compare_offset = 0;
                self.start_compare(globally_busy);
            }
        });

        if let Some(result) = self.comparison.clone() {
            self.show_comparison(ui, result, language, globally_busy);
        }
    }

    fn show_comparison(
        &mut self,
        ui: &mut egui::Ui,
        result: StorageComparisonPage,
        language: crate::language::Language,
        globally_busy: bool,
    ) {
        let busy = globally_busy || self.is_busy();
        if !result.comparison.comparable {
            ui.label(storage_history_text(
                language,
                "storage_history_cannot_compare",
                &[("reason", result.comparison.reason.unwrap_or_default())],
            ));
        } else {
            if let Some(delta) = result.comparison.delta {
                ui.strong(storage_history_text(
                    language,
                    "storage_history_total_change",
                    &[("delta", format!("{:+.2}", delta as f64 / 1_048_576.0))],
                ));
            }
            for row in &result.comparison.rows {
                ui.horizontal_wrapped(|ui| {
                    ui.label(storage_history_text(
                        language,
                        "storage_history_comparison_row",
                        &[
                            ("path", row.path.clone()),
                            ("delta", format!("{:+.2}", row.delta as f64 / 1_048_576.0)),
                        ],
                    ));
                    if row.after.is_some()
                        && ui
                            .small_button(crate::language::text(
                                language,
                                "storage_history_open_folder",
                            ))
                            .clicked()
                    {
                        let id = self.after.clone();
                        let path = row.path.clone();
                        self.start_action(
                            "storage_history_action_open_snapshot_folder",
                            globally_busy,
                            move |provider| {
                                provider
                                    .open(&id, &path)
                                    .map(|_| "Opened snapshot folder.".to_owned())
                            },
                        );
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy && self.compare_offset > 0,
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_previous_comparison",
                        )),
                    )
                    .clicked()
                {
                    self.compare_offset = self.compare_offset.saturating_sub(PAGE_SIZE);
                    self.start_compare(globally_busy);
                }
                if ui
                    .add_enabled(
                        !busy && self.compare_offset + PAGE_SIZE < result.total,
                        egui::Button::new(crate::language::text(
                            language,
                            "storage_history_next_comparison",
                        )),
                    )
                    .clicked()
                {
                    self.compare_offset += PAGE_SIZE;
                    self.start_compare(globally_busy);
                }
            });
        }
    }

    fn show_delete_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        globally_busy: bool,
    ) {
        if let Some((id, scope)) = self.delete_target.clone() {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(
                        language,
                        if scope {
                            "storage_history_confirm_delete_folder_warning"
                        } else {
                            "storage_history_confirm_delete_snapshot_warning"
                        },
                    ),
                );
                ui.checkbox(
                    &mut self.delete_confirmed,
                    crate::language::text(
                        language,
                        if scope {
                            "storage_history_confirm_delete_folder_checkbox"
                        } else {
                            "storage_history_confirm_delete_snapshot_checkbox"
                        },
                    ),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !(globally_busy || self.is_busy()) && self.delete_confirmed,
                            egui::Button::new(crate::language::text(
                                language,
                                "storage_history_confirm_delete",
                            )),
                        )
                        .clicked()
                    {
                        self.delete_target = None;
                        self.delete_confirmed = false;
                        self.before.clear();
                        self.after.clear();
                        self.comparison = None;
                        self.start_action(
                            "storage_history_action_delete",
                            globally_busy,
                            move |provider| {
                                provider
                                    .delete(&id, scope)
                                    .map(|_| "Storage history deleted.".to_owned())
                            },
                        );
                    }
                    if ui
                        .small_button(crate::language::text(language, "storage_history_cancel"))
                        .clicked()
                    {
                        self.delete_target = None;
                        self.delete_confirmed = false;
                    }
                });
            });
        }
    }

    fn start_list(&mut self) {
        if self.loading || self.capture_running {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let scope = self.scope.clone();
        let offset = self.offset;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list(&scope, offset));
        });
        self.list_receiver = Some(receiver);
        self.loading = true;
        self.error = None;
    }

    fn poll_list(&mut self, context: &egui::Context) {
        let received = self
            .list_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.list_receiver = None;
                self.loading = false;
                let selected = if self.scope.is_empty() {
                    result.scopes.first().map(|scope| scope.id.clone())
                } else if result.scopes.iter().any(|scope| scope.id == self.scope) {
                    Some(self.scope.clone())
                } else {
                    result.scopes.first().map(|scope| scope.id.clone())
                };
                let changed = selected.as_deref().unwrap_or_default() != self.scope;
                self.scope = selected.unwrap_or_default();
                if let Some(scope) = result.scopes.iter().find(|scope| scope.id == self.scope) {
                    self.daily = scope.daily;
                    self.growth_gib = scope
                        .growth_alert_bytes
                        .map(|value| format!("{:.2}", value as f64 / 1_073_741_824.0))
                        .unwrap_or_default();
                    self.free_percent = scope
                        .free_alert_percent
                        .map(|value| value.to_string())
                        .unwrap_or_default();
                }
                self.list = Some(result);
                if changed && !self.scope.is_empty() {
                    self.start_list();
                }
            }
            Some(Ok(Err(error))) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some("读取存储历史任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.loading {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_daily_check(&mut self, globally_busy: bool) {
        if !self.provider.daily_capture_supported()
            || self.daily_running
            || globally_busy
            || self.is_busy()
            || self.last_daily_check.elapsed() < Duration::from_secs(600)
        {
            return;
        }
        self.last_daily_check = Instant::now();
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.run_daily_capture());
        });
        self.daily_receiver = Some(receiver);
        self.daily_running = true;
    }

    fn poll_daily(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .daily_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(Some(capture)))) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.action_message = Some(storage_snapshot_message(
                    language,
                    "storage_history_label_daily_snapshot",
                    &capture,
                ));
                self.record_history(
                    language,
                    "storage_history_action_daily_snapshot",
                    storage_capture_history_detail(language, &capture),
                );
                self.start_list();
            }
            Some(Ok(Ok(None))) => {
                self.daily_receiver = None;
                self.daily_running = false;
            }
            Some(Ok(Err(error))) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.error = Some(format!("Daily storage capture failed: {error}"));
                self.record_history(
                    language,
                    "storage_history_action_daily_snapshot",
                    crate::language::text(language, "storage_history_history_capture_failed")
                        .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.error = Some("Daily storage capture worker exited unexpectedly.".to_owned());
                self.record_history(
                    language,
                    "storage_history_action_daily_snapshot",
                    crate::language::text(language, "storage_history_history_worker_exited")
                        .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.daily_running {
            context.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn start_capture(&mut self, globally_busy: bool) {
        if globally_busy || self.is_busy() || self.scope.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let scope = self.scope.clone();
        let cancellation = CancellationToken::default();
        self.capture_cancellation = cancellation.clone();
        let progress = Arc::clone(&self.capture_progress);
        if let Ok(mut value) = progress.lock() {
            *value = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let report = |value| {
                if let Ok(mut current) = progress.lock() {
                    *current = Some(value);
                }
            };
            let result = provider.capture(&scope, &cancellation, &report);
            let _ = sender.send(result);
        });
        self.capture_receiver = Some(receiver);
        self.capture_running = true;
        self.error = None;
        self.action_message = None;
    }

    fn poll_capture(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .capture_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(capture))) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.action_message = Some(storage_snapshot_message(
                    language,
                    "storage_history_label_snapshot",
                    &capture,
                ));
                self.record_history(
                    language,
                    "storage_history_action_snapshot",
                    storage_capture_history_detail(language, &capture),
                );
                self.start_list();
            }
            Some(Ok(Err(error))) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.error = Some(error);
                self.record_history(
                    language,
                    "storage_history_action_snapshot",
                    crate::language::text(language, "storage_history_history_capture_failed")
                        .to_owned(),
                );
                self.start_list();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.error = Some("Storage snapshot worker exited unexpectedly.".to_owned());
                self.record_history(
                    language,
                    "storage_history_action_snapshot",
                    crate::language::text(language, "storage_history_history_worker_exited")
                        .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.capture_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn start_action<F>(&mut self, label: &'static str, globally_busy: bool, action: F)
    where
        F: FnOnce(Arc<dyn KuduStorageHistoryProvider>) -> ActionResult + Send + 'static,
    {
        if globally_busy || self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(action(provider));
        });
        self.action_receiver = Some(receiver);
        self.action_running = true;
        self.action_label = Some(label);
        self.error = None;
    }

    fn poll_action(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .action_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(message))) => {
                self.action_receiver = None;
                self.action_running = false;
                self.action_message = Some(message);
                if let Some(label) = self.action_label.take() {
                    self.record_history(
                        language,
                        label,
                        crate::language::text(
                            language,
                            "storage_history_history_operation_complete",
                        )
                        .to_owned(),
                    );
                }
                self.start_list();
            }
            Some(Ok(Err(error))) => {
                self.action_receiver = None;
                self.action_running = false;
                self.error = Some(error);
                if let Some(label) = self.action_label.take() {
                    self.record_history(
                        language,
                        label,
                        crate::language::text(language, "storage_history_history_operation_failed")
                            .to_owned(),
                    );
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.action_receiver = None;
                self.action_running = false;
                self.error =
                    Some("Storage history operation worker exited unexpectedly.".to_owned());
                if let Some(label) = self.action_label.take() {
                    self.record_history(
                        language,
                        label,
                        crate::language::text(language, "storage_history_history_worker_exited")
                            .to_owned(),
                    );
                }
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.action_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn start_compare(&mut self, globally_busy: bool) {
        if globally_busy || self.is_busy() || self.before.is_empty() || self.after.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let before = self.before.clone();
        let after = self.after.clone();
        let offset = self.compare_offset;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.compare(&before, &after, offset));
        });
        self.compare_receiver = Some(receiver);
        self.compare_running = true;
        self.error = None;
    }

    fn poll_compare(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .compare_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.compare_receiver = None;
                self.compare_running = false;
                let detail = if result.comparison.comparable {
                    storage_history_text(
                        language,
                        "storage_history_history_compared",
                        &[("count", result.total.to_string())],
                    )
                } else {
                    crate::language::text(language, "storage_history_history_not_comparable")
                        .to_owned()
                };
                self.record_history(language, "storage_history_action_compare", detail);
                self.comparison = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.compare_receiver = None;
                self.compare_running = false;
                self.error = Some(error);
                self.record_history(
                    language,
                    "storage_history_action_compare",
                    crate::language::text(language, "storage_history_history_compare_failed")
                        .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.compare_receiver = None;
                self.compare_running = false;
                self.error =
                    Some("Storage snapshot comparison worker exited unexpectedly.".to_owned());
                self.record_history(
                    language,
                    "storage_history_action_compare",
                    crate::language::text(
                        language,
                        "storage_history_history_compare_worker_exited",
                    )
                    .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.compare_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn record_history(
        &mut self,
        language: crate::language::Language,
        action_key: &str,
        detail: String,
    ) {
        self.history_events.push(StorageHistoryEvent {
            action: crate::language::text(language, action_key).to_owned(),
            target: crate::language::text(language, "storage_history_target").to_owned(),
            detail,
        });
    }
}

fn parse_growth_alert(value: &str) -> Result<Option<u64>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0 && *value <= 931_322.0)
        .map(|value| Some((value * 1_073_741_824.0).round() as u64))
        .ok_or_else(|| "Growth alert must be greater than 0 and at most 931,322 GiB.".to_owned())
}

fn parse_free_alert(value: &str) -> Result<Option<u8>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|value| (1..=100).contains(value))
        .map(Some)
        .ok_or_else(|| "Free-space alert must be between 1 and 100 percent.".to_owned())
}

fn format_storage_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn storage_capture_history_detail(
    language: crate::language::Language,
    capture: &StorageCaptureResult,
) -> String {
    let status_key = match capture.snapshot.status {
        StorageSnapshotStatus::Complete => "storage_history_status_complete",
        StorageSnapshotStatus::Partial => "storage_history_status_partial",
        StorageSnapshotStatus::Cancelled => "storage_history_status_cancelled",
        StorageSnapshotStatus::Unavailable => "storage_history_status_unavailable",
    };
    storage_history_text(
        language,
        "storage_history_history_capture_detail",
        &[
            (
                "status",
                crate::language::text(language, status_key).to_owned(),
            ),
            ("files", capture.snapshot.files.to_string()),
            ("bytes", format_storage_bytes(capture.snapshot.total_bytes)),
            ("skipped", capture.snapshot.skipped.to_string()),
            ("errors", capture.snapshot.errors.to_string()),
        ],
    )
}

fn storage_snapshot_message(
    language: crate::language::Language,
    label_key: &str,
    capture: &StorageCaptureResult,
) -> String {
    let status_key = match capture.snapshot.status {
        StorageSnapshotStatus::Complete => "storage_history_status_complete",
        StorageSnapshotStatus::Partial => "storage_history_status_partial",
        StorageSnapshotStatus::Cancelled => "storage_history_status_cancelled",
        StorageSnapshotStatus::Unavailable => "storage_history_status_unavailable",
    };
    let mut message = storage_history_text(
        language,
        if capture.snapshot.reason.is_some() {
            "storage_history_snapshot_result_with_reason"
        } else {
            "storage_history_snapshot_result"
        },
        &[
            (
                "label",
                crate::language::text(language, label_key).to_owned(),
            ),
            (
                "status",
                crate::language::text(language, status_key).to_owned(),
            ),
            (
                "reason",
                capture.snapshot.reason.clone().unwrap_or_default(),
            ),
        ],
    );
    if let Some(alert) = &capture.alert {
        message = storage_history_text(
            language,
            "storage_history_snapshot_alert",
            &[("message", message), ("alert", alert.clone())],
        );
    }
    if let Some(error) = &capture.alert_error {
        message = storage_history_text(
            language,
            "storage_history_snapshot_alert_error",
            &[("message", message), ("error", error.clone())],
        );
    }
    message
}

fn localized_storage_history_message(language: crate::language::Language, message: &str) -> String {
    let exact = [
        (
            "No folder was added.",
            "storage_history_error_no_folder_added",
        ),
        (
            "Tracked folder added or updated.",
            "storage_history_result_folder_saved",
        ),
        (
            "Tracking settings saved.",
            "storage_history_result_settings_saved",
        ),
        (
            "Storage snapshot exported.",
            "storage_history_result_exported",
        ),
        (
            "Opened snapshot folder.",
            "storage_history_result_folder_opened",
        ),
        ("Storage history deleted.", "storage_history_result_deleted"),
        (
            "Daily storage capture worker exited unexpectedly.",
            "storage_history_error_daily_worker",
        ),
        (
            "Storage snapshot worker exited unexpectedly.",
            "storage_history_error_capture_worker",
        ),
        (
            "Storage history operation worker exited unexpectedly.",
            "storage_history_error_action_worker",
        ),
        (
            "Storage snapshot comparison worker exited unexpectedly.",
            "storage_history_error_compare_worker",
        ),
        (
            "读取存储历史任务意外退出。",
            "storage_history_error_list_worker",
        ),
        (
            "Growth alert must be greater than 0 and at most 931,322 GiB.",
            "storage_history_error_growth_alert",
        ),
        (
            "Free-space alert must be between 1 and 100 percent.",
            "storage_history_error_free_alert",
        ),
    ];
    if let Some((_, key)) = exact.iter().find(|(candidate, _)| *candidate == message) {
        return crate::language::text(language, key).to_owned();
    }
    if let Some(detail) = message.strip_prefix("Daily storage capture failed: ") {
        return storage_history_text(
            language,
            "storage_history_error_daily_capture",
            &[("detail", detail.to_owned())],
        );
    }
    message.to_owned()
}

fn storage_history_text(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else {
            rendered.push_str(rest);
            return rendered;
        };
        let name = &rest[1..close];
        if let Some((_, replacement)) = values.iter().find(|(candidate, _)| *candidate == name) {
            rendered.push_str(replacement);
        } else {
            rendered.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);
    rendered
}
