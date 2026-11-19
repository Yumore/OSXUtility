use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::kudu_privacy_shield::{
    category_unprotected_ids, find_windows_privacy_setting, selected_unprotected_ids,
    KuduPrivacyApplyResult, KuduPrivacyCategory, KuduPrivacyOperation, KuduPrivacyScanProgress,
    KuduPrivacySetting, KuduPrivacyShieldProvider, KuduPrivacyShieldState,
};
use app_material::ThemeMode;
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct ScanCompletion(Result<KuduPrivacyShieldState, String>);

struct ActionCompletion {
    result: KuduPrivacyApplyResult,
    history_error: Option<String>,
    operation: KuduPrivacyOperation,
    attempted: usize,
}

type HistoryEvent = (String, String, String);

/// Settings-only half of the Windows Kudu Privacy Shield.
pub(super) struct WindowsPrivacySettingsPanel {
    provider: Option<Arc<dyn KuduPrivacyShieldProvider>>,
    history: Arc<dyn KuduHistoryProvider>,
    initialization_error: Option<String>,
    state: Option<KuduPrivacyShieldState>,
    scan_receiver: Option<mpsc::Receiver<ScanCompletion>>,
    progress_receiver: Option<mpsc::Receiver<KuduPrivacyScanProgress>>,
    action_receiver: Option<mpsc::Receiver<ActionCompletion>>,
    progress: Option<KuduPrivacyScanProgress>,
    scan_error: Option<String>,
    notice: Option<String>,
    search: String,
    scan_started: bool,
    scan_pending: bool,
    history_events: Vec<HistoryEvent>,
}

impl WindowsPrivacySettingsPanel {
    #[cfg(windows)]
    pub(super) fn new() -> Self {
        let history: Arc<dyn KuduHistoryProvider> =
            Arc::new(app_platform_windows::WindowsKuduHistory::default());
        let provider = app_platform_windows::kudu_user_data_directory()
            .and_then(|directory| {
                let recovery: Arc<dyn app_core::kudu_recovery::KuduRecoveryProvider> =
                    Arc::new(app_platform_windows::WindowsKuduRecovery);
                app_platform_windows::WindowsKuduPrivacyShield::new(recovery, directory)
            })
            .map(|provider| Arc::new(provider) as Arc<dyn KuduPrivacyShieldProvider>);
        let (provider, initialization_error) = match provider {
            Ok(provider) => (Some(provider), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            provider,
            history,
            initialization_error,
            state: None,
            scan_receiver: None,
            progress_receiver: None,
            action_receiver: None,
            progress: None,
            scan_error: None,
            notice: None,
            search: String::new(),
            scan_started: false,
            scan_pending: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.scan_receiver.is_some() || self.action_receiver.is_some()
    }

    #[cfg(windows)]
    pub(super) fn refresh_on_entry(&mut self, host_busy: bool) {
        if self.is_busy() {
            return;
        }
        self.scan_started = false;
        self.scan_pending = self.provider.is_some();
        self.start_pending_scan_if_idle(host_busy);
    }

    #[cfg(windows)]
    pub(super) fn take_history_event(&mut self) -> Option<HistoryEvent> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        if let Some(receiver) = &self.progress_receiver {
            for progress in receiver.try_iter() {
                self.progress = Some(progress);
            }
        }
        if let Some(receiver) = &self.scan_receiver {
            match receiver.try_recv() {
                Ok(ScanCompletion(result)) => {
                    self.scan_receiver = None;
                    self.progress_receiver = None;
                    self.progress = None;
                    match result {
                        Ok(state) => {
                            self.state = Some(state);
                            self.scan_error = None;
                        }
                        Err(error) => self.scan_error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scan_receiver = None;
                    self.progress_receiver = None;
                    self.progress = None;
                    self.scan_error = Some(
                        crate::language::text(language, "privacy_scan_stopped_unexpectedly").into(),
                    );
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.action_receiver {
            match receiver.try_recv() {
                Ok(completion) => {
                    self.action_receiver = None;
                    self.notice = Some(action_message(&completion, language));
                    let action = match completion.operation {
                        KuduPrivacyOperation::Apply => "Protect Windows privacy settings",
                        KuduPrivacyOperation::Revert => "Restore Windows privacy settings",
                    };
                    self.history_events.push((
                        action.to_owned(),
                        "Windows Privacy Shield".to_owned(),
                        format!(
                            "Attempted {} setting(s): {} succeeded, {} failed.",
                            completion.attempted,
                            completion.result.succeeded,
                            completion.result.failed
                        ),
                    ));
                    self.scan_pending = self.provider.is_some();
                    self.start_pending_scan_if_idle(false);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.action_receiver = None;
                    self.notice = Some(
                        crate::language::text(language, "privacy_operation_stopped_unexpectedly")
                            .into(),
                    );
                    self.history_events.push((
                        "Change Windows privacy settings".to_owned(),
                        "Windows Privacy Shield".to_owned(),
                        "The operation stopped unexpectedly; scan settings again.".to_owned(),
                    ));
                    self.scan_pending = self.provider.is_some();
                    self.start_pending_scan_if_idle(false);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        self.poll(ui.ctx(), language);
        if !self.scan_started && self.provider.is_some() {
            self.scan_pending = true;
        }
        self.start_pending_scan_if_idle(host_busy);

        ui.label(text("privacy_description"));
        ui.horizontal(|ui| {
            let busy = host_busy || self.is_busy() || self.scan_pending;
            if ui
                .add_enabled(
                    !busy && self.provider.is_some(),
                    egui::Button::new(text("privacy_rescan")),
                )
                .clicked()
            {
                self.scan_error = None;
                self.notice = None;
                self.scan_pending = true;
                self.start_pending_scan_if_idle(host_busy);
            }
            if let Some(state) = &self.state {
                let ids = selected_unprotected_ids(state);
                if ui
                    .add_enabled(
                        !busy && !ids.is_empty(),
                        egui::Button::new(
                            text("privacy_protect_all").replace("{}", &ids.len().to_string()),
                        ),
                    )
                    .clicked()
                {
                    self.start_operation(ids, KuduPrivacyOperation::Apply, true, None);
                }
            }
        });
        if host_busy {
            crate::loading(ui, text("privacy_waiting_for_security"));
        }
        if self.is_busy() {
            if let Some(progress) = &self.progress {
                let fraction = if progress.total == 0 {
                    0.0
                } else {
                    progress.current as f32 / progress.total as f32
                };
                let current_label = find_windows_privacy_setting(progress.current_label)
                    .map(|setting| {
                        privacy_setting_text(language, setting.id, "label", setting.label)
                    })
                    .unwrap_or(progress.current_label);
                ui.add(
                    egui::ProgressBar::new(fraction).text(
                        text("privacy_progress")
                            .replace("{current}", &progress.current.to_string())
                            .replace("{total}", &progress.total.to_string())
                            .replace("{label}", current_label),
                    ),
                );
            } else {
                crate::loading(ui, text("privacy_scanning"));
            }
        } else if self.scan_pending && host_busy {
            crate::loading(ui, text("privacy_scan_queued"));
        }
        if let Some(error) = &self.initialization_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(error) = &self.scan_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }

        let Some(state) = self.state.clone() else {
            if !self.is_busy() && !self.scan_pending && self.initialization_error.is_none() {
                ui.label(text("privacy_no_scan_results"));
            }
            return;
        };
        let unknown = state
            .settings
            .iter()
            .filter(|setting| setting.scan_error.is_some())
            .count();
        let known_total = state.total.saturating_sub(unknown);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(text("privacy_score").replace("{}", &state.score.to_string()))
                    .strong()
                    .size(18.0),
            );
            ui.label(
                text("privacy_score_summary")
                    .replace("{protected}", &state.protected.to_string())
                    .replace("{total}", &known_total.to_string())
                    .replace(
                        "{unprotected}",
                        &known_total.saturating_sub(state.protected).to_string(),
                    )
                    .replace("{unknown}", &unknown.to_string()),
            );
        });
        ui.add(
            egui::ProgressBar::new(state.score as f32 / 100.0)
                .fill(score_color(state.score))
                .text(format!("{}%", state.score)),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(text("privacy_search_hint"))
                .desired_width(300.0),
        );

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(560.0)
            .show(ui, |ui| {
                for category in KuduPrivacyCategory::ALL {
                    let rows = state
                        .settings
                        .iter()
                        .filter(|setting| {
                            setting.category == category
                                && setting_matches(setting, &self.search, language)
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    if rows.is_empty() {
                        continue;
                    }
                    let ids = category_unprotected_ids(&state, category);
                    let unprotected = ids.len();
                    let known_rows = rows
                        .iter()
                        .filter(|setting| setting.scan_error.is_none())
                        .count();
                    let protected_rows = rows
                        .iter()
                        .filter(|setting| setting.scan_error.is_none() && setting.enabled)
                        .count();
                    let unknown_rows = rows.len().saturating_sub(known_rows);
                    let busy = host_busy || self.is_busy() || self.scan_pending;
                    ui.horizontal_wrapped(|ui| {
                        ui.heading(category_label(language, category));
                        ui.label(
                            text("privacy_category_summary")
                                .replace("{protected}", &protected_rows.to_string())
                                .replace("{total}", &known_rows.to_string())
                                .replace("{unknown}", &unknown_rows.to_string()),
                        );
                        if ui
                            .add_enabled(
                                !busy && unprotected > 0,
                                egui::Button::new(
                                    text("privacy_protect_category")
                                        .replace("{}", &unprotected.to_string()),
                                ),
                            )
                            .clicked()
                        {
                            self.start_operation(
                                ids,
                                KuduPrivacyOperation::Apply,
                                true,
                                Some(category),
                            );
                        }
                    });
                    crate::material_card(ui, theme, |ui| {
                        for setting in rows {
                            self.show_setting_row(ui, &setting, busy, language);
                        }
                    });
                    ui.add_space(8.0);
                }
            });
    }

    fn start_pending_scan_if_idle(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || !self.scan_pending || self.provider.is_none() {
            return;
        }
        let Some(provider) = self.provider.as_ref().cloned() else {
            return;
        };
        let (progress_sender, progress_receiver) = mpsc::channel();
        let (sender, receiver) = mpsc::channel();
        self.progress = None;
        self.scan_error = None;
        self.progress_receiver = Some(progress_receiver);
        self.scan_receiver = Some(receiver);
        self.scan_pending = false;
        self.scan_started = true;
        thread::spawn(move || {
            let result = provider.scan(&mut |progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = sender.send(ScanCompletion(result));
        });
    }

    fn start_operation(
        &mut self,
        ids: Vec<String>,
        operation: KuduPrivacyOperation,
        record_history: bool,
        category: Option<KuduPrivacyCategory>,
    ) {
        if ids.is_empty() || self.is_busy() || self.scan_pending {
            return;
        }
        let Some(before_state) = self.state.clone() else {
            return;
        };
        let Some(provider) = self.provider.as_ref().cloned() else {
            return;
        };
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        self.notice = None;
        self.action_receiver = Some(receiver);
        thread::spawn(move || {
            let started = Instant::now();
            let result = match operation {
                KuduPrivacyOperation::Apply => provider.apply(&ids),
                KuduPrivacyOperation::Revert => provider.revert(&ids),
            };
            let history_error = if record_history {
                let entry = privacy_history_entry(
                    &before_state,
                    &ids,
                    &result,
                    started.elapsed().as_millis() as u64,
                    category,
                );
                history.record(entry).err()
            } else {
                None
            };
            let _ = sender.send(ActionCompletion {
                result,
                history_error,
                operation,
                attempted: ids.len(),
            });
        });
    }

    fn show_setting_row(
        &mut self,
        ui: &mut egui::Ui,
        setting: &KuduPrivacySetting,
        busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(privacy_setting_text(
                        language,
                        setting.id,
                        "label",
                        setting.label,
                    ))
                    .strong(),
                );
                ui.small(privacy_setting_text(
                    language,
                    setting.id,
                    "description",
                    setting.description,
                ));
                if setting.category == KuduPrivacyCategory::Location {
                    ui.small(text("privacy_source_winutil"));
                }
                if setting.requires_admin {
                    ui.small(
                        RichText::new(text("privacy_requires_admin"))
                            .color(app_material::warning()),
                    );
                }
                if let Some(error) = &setting.scan_error {
                    ui.small(
                        RichText::new(text("privacy_state_unknown").replace("{error}", error))
                            .color(app_material::error()),
                    );
                } else if !setting.reversible {
                    ui.small(
                        RichText::new(text("privacy_no_safe_restore"))
                            .color(app_material::text_secondary()),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut protected = setting.enabled;
                let label = if protected {
                    text("privacy_protected")
                } else {
                    text("privacy_not_protected")
                };
                let response = ui.add_enabled(
                    setting_toggle_allowed(setting, busy),
                    egui::Checkbox::new(&mut protected, label),
                );
                if response.changed() {
                    self.start_operation(
                        vec![setting.id.to_owned()],
                        if protected {
                            KuduPrivacyOperation::Apply
                        } else {
                            KuduPrivacyOperation::Revert
                        },
                        false,
                        None,
                    );
                }
            });
        });
        ui.separator();
    }
}

fn setting_matches(
    setting: &KuduPrivacySetting,
    query: &str,
    language: crate::language::Language,
) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || format!(
            "{} {} {} {} {} {}",
            privacy_setting_text(language, setting.id, "label", setting.label),
            privacy_setting_text(language, setting.id, "description", setting.description),
            setting.label,
            setting.description,
            setting.id,
            category_label(language, setting.category)
        )
        .to_lowercase()
        .contains(&query)
}

fn setting_toggle_allowed(setting: &KuduPrivacySetting, busy: bool) -> bool {
    !busy && setting.scan_error.is_none() && (!setting.enabled || setting.reversible)
}

fn category_label(
    language: crate::language::Language,
    category: KuduPrivacyCategory,
) -> &'static str {
    match category {
        KuduPrivacyCategory::Telemetry => {
            crate::language::text(language, "privacy_category_telemetry")
        }
        KuduPrivacyCategory::Ads => crate::language::text(language, "privacy_category_ads"),
        KuduPrivacyCategory::Search => crate::language::text(language, "privacy_category_search"),
        KuduPrivacyCategory::Sync => crate::language::text(language, "privacy_category_sync"),
        KuduPrivacyCategory::Services => {
            crate::language::text(language, "privacy_category_services")
        }
        KuduPrivacyCategory::Tasks => crate::language::text(language, "privacy_category_tasks"),
        KuduPrivacyCategory::Ai => crate::language::text(language, "privacy_category_ai"),
        KuduPrivacyCategory::Browser => crate::language::text(language, "privacy_category_browser"),
        KuduPrivacyCategory::Location => {
            crate::language::text(language, "privacy_category_location")
        }
    }
}

fn score_color(score: u8) -> Color32 {
    if score >= 80 {
        Color32::from_rgb(46, 160, 67)
    } else if score >= 50 {
        Color32::from_rgb(214, 143, 20)
    } else {
        Color32::from_rgb(190, 55, 45)
    }
}

fn action_message(completion: &ActionCompletion, language: crate::language::Language) -> String {
    let text = |key| crate::language::text(language, key);
    let mut message = text("privacy_operation_completed")
        .replace("{succeeded}", &completion.result.succeeded.to_string())
        .replace("{failed}", &completion.result.failed.to_string());
    for failure in &completion.result.errors {
        message.push_str(
            &text("privacy_operation_error_detail")
                .replace(
                    "{label}",
                    &privacy_setting_text(language, &failure.id, "label", &failure.label),
                )
                .replace("{reason}", &failure.reason),
        );
    }
    if let Some(error) = &completion.history_error {
        message.push_str(&text("privacy_history_save_failed").replace("{error}", error));
    }
    message
}

fn privacy_setting_text<'a>(
    language: crate::language::Language,
    id: &str,
    field: &str,
    fallback: &'a str,
) -> &'a str {
    let setting_id = id.replace('-', "_");
    let key = format!("privacy_setting_{setting_id}_{field}");
    let translated = crate::language::text(language, &key);
    if translated == "Unknown" {
        fallback
    } else {
        translated
    }
}

fn privacy_history_entry(
    state: &KuduPrivacyShieldState,
    ids: &[String],
    result: &KuduPrivacyApplyResult,
    duration: u64,
    category: Option<KuduPrivacyCategory>,
) -> ScanHistoryEntry {
    let failed = result
        .errors
        .iter()
        .map(|item| item.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut grouped = BTreeMap::<String, (u64, u64)>::new();
    for id in ids {
        if let Some(setting) = state.settings.iter().find(|setting| setting.id == id) {
            let group = grouped
                .entry(
                    category
                        .map(|value| value.key().to_owned())
                        .unwrap_or_else(|| setting.category.key().to_owned()),
                )
                .or_default();
            group.0 += 1;
            if !failed.contains(id.as_str()) {
                group.1 += 1;
            }
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = now.as_millis().min(u128::from(u64::MAX)) as u64;
    ScanHistoryEntry {
        id: millis.to_string(),
        entry_type: HistoryEntryType::Privacy,
        timestamp: format_unix_timestamp(millis),
        duration,
        total_items_found: ids.len() as u64,
        total_items_cleaned: result.succeeded as u64,
        total_items_skipped: 0,
        total_space_saved: 0,
        categories: grouped
            .into_iter()
            .map(|(name, (found, cleaned))| HistoryCategory {
                name,
                items_found: found,
                items_cleaned: cleaned,
                space_saved: 0,
                category_type: None,
            })
            .collect(),
        error_count: result.failed as u64,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

fn format_unix_timestamp(unix_millis: u64) -> String {
    let seconds = unix_millis / 1_000;
    let days = seconds / 86_400;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        within_day / 3_600,
        within_day / 60 % 60,
        within_day % 60,
        unix_millis % 1_000
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}
