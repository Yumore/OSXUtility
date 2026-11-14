use app_core::win11_upgrade_compatibility::{
    Win11CompatibilityOutcome, Win11CompatibilityPreflight, Win11CompatibilityStatus,
    Win11UpgradeCompatibilityProvider,
};
use eframe::egui;
use std::sync::{mpsc, Arc};
use std::thread;

const APPLY_CONFIRMATION: &str = "ALLOW-WIN11-COMPAT-BYPASS";
const REVERT_CONFIRMATION: &str = "RESTORE-WIN11-COMPATIBILITY";

#[derive(Clone, Copy)]
enum PendingAction {
    Preflight,
    Apply,
    Revert,
}

enum WorkerMessage {
    Preflight(Result<Win11CompatibilityPreflight, String>),
    Operation(Result<Win11CompatibilityOutcome, String>),
}

pub(super) struct Win11UpgradeCompatibilityPanel {
    provider: Arc<dyn Win11UpgradeCompatibilityProvider>,
    running: Option<PendingAction>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    preflight: Option<Win11CompatibilityPreflight>,
    outcome: Option<Win11CompatibilityOutcome>,
    error: Option<String>,
    apply_confirmed: bool,
    apply_confirmation: String,
    revert_run_id: String,
    revert_confirmed: bool,
    revert_confirmation: String,
    history_event: Option<(String, String, String)>,
}

impl Win11UpgradeCompatibilityPanel {
    pub(super) fn new(provider: Arc<dyn Win11UpgradeCompatibilityProvider>) -> Self {
        Self {
            provider,
            running: None,
            receiver: None,
            preflight: None,
            outcome: None,
            error: None,
            apply_confirmed: false,
            apply_confirmation: String::new(),
            revert_run_id: String::new(),
            revert_confirmed: false,
            revert_confirmation: String::new(),
            history_event: None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.running.is_some()
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let message = match self.receiver.as_ref() {
            Some(receiver) => receiver.try_recv(),
            None => return,
        };
        match message {
            Ok(WorkerMessage::Preflight(Ok(preflight))) => {
                self.receiver = None;
                self.running = None;
                self.preflight = Some(preflight);
                self.error = None;
            }
            Ok(WorkerMessage::Preflight(Err(error))) => {
                self.receiver = None;
                self.running = None;
                self.error = Some(error);
            }
            Ok(WorkerMessage::Operation(Ok(outcome))) => {
                let action = self.running;
                self.receiver = None;
                self.running = None;
                if let Some(run_id) = &outcome.run_id {
                    self.revert_run_id.clone_from(run_id);
                }
                self.outcome = Some(outcome.clone());
                self.error = None;
                let status = match outcome.status {
                    Win11CompatibilityStatus::Success => {
                        crate::language::text(language, "win11_upgrade_history_success")
                    }
                    Win11CompatibilityStatus::Partial => {
                        crate::language::text(language, "win11_upgrade_history_partial")
                    }
                    Win11CompatibilityStatus::Preview => {
                        crate::language::text(language, "win11_upgrade_history_preview")
                    }
                    Win11CompatibilityStatus::Failure => {
                        crate::language::text(language, "win11_upgrade_history_failed")
                    }
                };
                self.history_event = Some((
                    crate::language::text(language, "win11_upgrade_history_title").to_owned(),
                    crate::language::text(
                        language,
                        match action {
                            Some(PendingAction::Revert) => "win11_upgrade_history_revert",
                            _ => "win11_upgrade_history_apply",
                        },
                    )
                    .to_owned(),
                    status.to_owned(),
                ));
            }
            Ok(WorkerMessage::Operation(Err(error))) => {
                let action = self.running;
                self.receiver = None;
                self.running = None;
                self.error = Some(error);
                self.history_event = Some((
                    crate::language::text(language, "win11_upgrade_history_title").to_owned(),
                    crate::language::text(
                        language,
                        match action {
                            Some(PendingAction::Revert) => "win11_upgrade_history_revert",
                            _ => "win11_upgrade_history_apply",
                        },
                    )
                    .to_owned(),
                    crate::language::text(language, "win11_upgrade_history_failed").to_owned(),
                ));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                let action = self.running;
                self.receiver = None;
                self.running = None;
                self.error = Some(
                    crate::language::text(
                        language,
                        if matches!(action, Some(PendingAction::Preflight)) {
                            "win11_upgrade_preflight_disconnected"
                        } else {
                            "win11_upgrade_operation_disconnected"
                        },
                    )
                    .to_owned(),
                );
                if !matches!(action, Some(PendingAction::Preflight)) {
                    self.history_event = Some((
                        crate::language::text(language, "win11_upgrade_history_title").to_owned(),
                        crate::language::text(
                            language,
                            match action {
                                Some(PendingAction::Revert) => "win11_upgrade_history_revert",
                                _ => "win11_upgrade_history_apply",
                            },
                        )
                        .to_owned(),
                        crate::language::text(language, "win11_upgrade_history_failed").to_owned(),
                    ));
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        self.history_event.take()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let running = self.running.is_some();
        let operation_available = !running && !other_operations_busy;
        ui.heading(crate::language::text(language, "win11_upgrade_title"));
        ui.label(crate::language::text(language, "win11_upgrade_description"));
        ui.colored_label(
            app_material::warning(),
            crate::language::text(language, "win11_upgrade_compatibility_warning"),
        );

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    operation_available,
                    egui::Button::new(crate::language::text(
                        language,
                        "win11_upgrade_preflight_button",
                    )),
                )
                .clicked()
            {
                self.start_preflight(other_operations_busy);
            }
        });

        if let Some(preflight) = &self.preflight {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.strong(crate::language::text(
                    language,
                    "win11_upgrade_preflight_title",
                ));
                ui.label(crate::language::text_with_values(
                    language,
                    "win11_upgrade_admin_status",
                    &[(
                        "status",
                        crate::language::text(
                            language,
                            if preflight.is_administrator {
                                "win11_upgrade_yes"
                            } else {
                                "win11_upgrade_no"
                            },
                        )
                        .to_owned(),
                    )],
                ));
                ui.label(crate::language::text_with_values(
                    language,
                    "win11_upgrade_registry_state",
                    &[
                        ("path", preflight.registry_path.clone()),
                        ("name", preflight.value_name.clone()),
                        (
                            "key",
                            crate::language::text(
                                language,
                                if preflight.key_exists {
                                    "win11_upgrade_exists"
                                } else {
                                    "win11_upgrade_missing"
                                },
                            )
                            .to_owned(),
                        ),
                        (
                            "value_exists",
                            crate::language::text(
                                language,
                                if preflight.value_exists {
                                    "win11_upgrade_exists"
                                } else {
                                    "win11_upgrade_missing"
                                },
                            )
                            .to_owned(),
                        ),
                        (
                            "kind",
                            preflight
                                .value_kind
                                .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                        ),
                        (
                            "data",
                            preflight
                                .value
                                .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                        ),
                    ],
                ));
            });
        }

        ui.separator();
        ui.strong(crate::language::text(language, "win11_upgrade_apply_title"));
        ui.checkbox(
            &mut self.apply_confirmed,
            crate::language::text(language, "win11_upgrade_apply_confirm"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_upgrade_confirmation_phrase",
            ));
            ui.add_enabled(
                !running,
                egui::TextEdit::singleline(&mut self.apply_confirmation)
                    .desired_width(290.0)
                    .hint_text(APPLY_CONFIRMATION),
            );
            if ui
                .add_enabled(
                    operation_available
                        && self.apply_confirmed
                        && self.apply_confirmation == APPLY_CONFIRMATION,
                    egui::Button::new(crate::language::text(
                        language,
                        "win11_upgrade_apply_button",
                    )),
                )
                .clicked()
            {
                self.start_operation(PendingAction::Apply, other_operations_busy);
            }
        });

        ui.separator();
        ui.strong(crate::language::text(
            language,
            "win11_upgrade_revert_title",
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_upgrade_run_id_label",
            ));
            ui.add_enabled(
                !running,
                egui::TextEdit::singleline(&mut self.revert_run_id)
                    .desired_width(290.0)
                    .hint_text(crate::language::text(language, "win11_upgrade_run_id_hint")),
            );
        });
        ui.checkbox(
            &mut self.revert_confirmed,
            crate::language::text(language, "win11_upgrade_revert_confirm"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_upgrade_confirmation_phrase",
            ));
            ui.add_enabled(
                !running,
                egui::TextEdit::singleline(&mut self.revert_confirmation)
                    .desired_width(290.0)
                    .hint_text(REVERT_CONFIRMATION),
            );
            if ui
                .add_enabled(
                    operation_available
                        && self.revert_confirmed
                        && !self.revert_run_id.trim().is_empty()
                        && self.revert_confirmation == REVERT_CONFIRMATION,
                    egui::Button::new(crate::language::text(
                        language,
                        "win11_upgrade_revert_button",
                    )),
                )
                .clicked()
            {
                self.start_operation(PendingAction::Revert, other_operations_busy);
            }
        });

        if running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    match self.running {
                        Some(PendingAction::Preflight) => "win11_upgrade_preflight_running",
                        _ => "win11_upgrade_operation_running",
                    },
                ));
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(outcome) = &self.outcome {
            let (color, status_key) = match outcome.status {
                Win11CompatibilityStatus::Preview => {
                    (app_material::warning(), "win11_upgrade_status_preview")
                }
                Win11CompatibilityStatus::Success => {
                    (app_material::success(), "win11_upgrade_status_success")
                }
                Win11CompatibilityStatus::Partial => {
                    (app_material::warning(), "win11_upgrade_status_partial")
                }
                Win11CompatibilityStatus::Failure => {
                    (app_material::error(), "win11_upgrade_status_failed")
                }
            };
            ui.separator();
            ui.colored_label(color, crate::language::text(language, status_key));
            ui.label(&outcome.message);
            if let Some(run_id) = &outcome.run_id {
                ui.label(crate::language::text_with_values(
                    language,
                    "win11_upgrade_run_id_value",
                    &[("id", run_id.clone())],
                ));
            }
            if let Some(path) = &outcome.journal_path {
                ui.label(crate::language::text_with_values(
                    language,
                    "win11_upgrade_journal_path",
                    &[("path", path.clone())],
                ));
            }
        }
    }

    fn start_preflight(&mut self, other_operations_busy: bool) {
        if self.busy() || other_operations_busy {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Preflight(
                provider.preflight().map_err(|error| error.to_string()),
            ));
        });
        self.receiver = Some(receiver);
        self.running = Some(PendingAction::Preflight);
        self.preflight = None;
        self.outcome = None;
        self.error = None;
    }

    fn start_operation(&mut self, action: PendingAction, other_operations_busy: bool) {
        if self.busy() || other_operations_busy {
            return;
        }
        match action {
            PendingAction::Apply
                if !self.apply_confirmed || self.apply_confirmation != APPLY_CONFIRMATION =>
            {
                return;
            }
            PendingAction::Revert
                if !self.revert_confirmed
                    || self.revert_confirmation != REVERT_CONFIRMATION
                    || self.revert_run_id.trim().is_empty() =>
            {
                return;
            }
            PendingAction::Preflight | PendingAction::Apply | PendingAction::Revert => {}
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        match action {
            PendingAction::Apply => {
                thread::spawn(move || {
                    let _ = sender.send(WorkerMessage::Operation(
                        provider.apply().map_err(|error| error.to_string()),
                    ));
                });
                self.apply_confirmed = false;
                self.apply_confirmation.clear();
            }
            PendingAction::Revert => {
                let run_id = self.revert_run_id.trim().to_owned();
                thread::spawn(move || {
                    let _ = sender.send(WorkerMessage::Operation(
                        provider.revert(&run_id).map_err(|error| error.to_string()),
                    ));
                });
                self.revert_confirmed = false;
                self.revert_confirmation.clear();
            }
            PendingAction::Preflight => return,
        }
        self.receiver = Some(receiver);
        self.running = Some(action);
        self.preflight = None;
        self.outcome = None;
        self.error = None;
    }
}
