use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::{loading, material_card};
use app_core::status::OperationStatus;
use app_material::ThemeMode;
use eframe::egui;
use std::sync::mpsc;

pub struct AssociationRestorePanel {
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
    activity_language: crate::language::Language,
    confirmed: bool,
    confirmation_phrase: String,
    running: bool,
    receiver: Option<mpsc::Receiver<Result<String, String>>>,
    result: Option<String>,
    error: Option<String>,
    completed: Option<bool>,
}

impl AssociationRestorePanel {
    pub fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self {
            activity_tasks,
            activity: None,
            activity_language: crate::language::Language::SimplifiedChinese,
            confirmed: false,
            confirmation_phrase: String::new(),
            running: false,
            receiver: None,
            result: None,
            error: None,
            completed: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.running
    }

    pub fn take_completed(&mut self) -> Option<bool> {
        self.completed.take()
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let received = self.receiver.as_ref().map(mpsc::Receiver::try_recv);
        match received {
            Some(Ok(Ok(message))) => {
                let notify_failed = message.starts_with(NOTIFY_FAILED_PREFIX);
                self.receiver = None;
                self.running = false;
                if let Some(activity) = self.activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &message,
                    ));
                }
                self.finish_activity(
                    if notify_failed {
                        OperationStatus::Partial
                    } else {
                        OperationStatus::Success
                    },
                    crate::language::text(
                        self.activity_language,
                        if notify_failed {
                            "association_restore_activity_partial"
                        } else {
                            "association_restore_history_success"
                        },
                    ),
                );
                self.result = Some(message);
                self.error = None;
                self.confirmed = false;
                self.confirmation_phrase.clear();
                self.completed = Some(true);
            }
            Some(Ok(Err(error))) => {
                self.receiver = None;
                self.running = false;
                if let Some(activity) = self.activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &error,
                    ));
                }
                self.finish_activity(
                    OperationStatus::Failure,
                    crate::language::text(
                        self.activity_language,
                        "association_restore_history_failed",
                    ),
                );
                self.error = Some(error);
                self.result = None;
                self.completed = Some(false);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.receiver = None;
                self.running = false;
                self.finish_activity(
                    OperationStatus::Unknown,
                    crate::language::text(
                        self.activity_language,
                        "association_restore_activity_unknown",
                    ),
                );
                self.error = Some(String::new());
                self.result = None;
                self.completed = Some(false);
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.running {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub fn show<F>(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_operations_busy: bool,
        confirmation: &'static str,
        restore: F,
    ) where
        F: FnOnce(String) -> Result<String, String> + Send + 'static,
    {
        let text = |key| crate::language::text(language, key);
        let busy = other_operations_busy || self.is_busy();
        let mut requested_phrase = None;

        material_card(ui, theme, |ui| {
            ui.heading(text("association_restore_title"));
            ui.label(text("association_restore_description"));
            ui.colored_label(app_material::warning(), text("association_restore_warning"));

            if self.running {
                loading(ui, text("association_restore_running"));
            }
            ui.checkbox(
                &mut self.confirmed,
                text("association_restore_confirm_checkbox"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(text("association_restore_phrase").replace("{phrase}", confirmation));
                ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.confirmation_phrase).desired_width(300.0),
                );
                let authorized = self.confirmed && self.confirmation_phrase == confirmation;
                if ui
                    .add_enabled(
                        !busy && authorized,
                        egui::Button::new(text("association_restore_action")),
                    )
                    .clicked()
                {
                    requested_phrase = Some(self.confirmation_phrase.clone());
                }
            });

            if let Some(message) = &self.result {
                ui.colored_label(
                    if message.starts_with(NOTIFY_FAILED_PREFIX) {
                        app_material::warning()
                    } else {
                        app_material::success()
                    },
                    format_success_message(message, language),
                );
            }
            if let Some(error) = &self.error {
                let message = if error.is_empty() {
                    text("association_restore_stopped").to_owned()
                } else {
                    text("association_restore_failed").replace("{error}", error)
                };
                ui.colored_label(app_material::error(), message);
            }
        });

        if let Some(phrase) = requested_phrase {
            self.start(phrase, confirmation, language, restore);
        }
    }

    fn start<F>(
        &mut self,
        phrase: String,
        confirmation: &'static str,
        language: crate::language::Language,
        restore: F,
    ) where
        F: FnOnce(String) -> Result<String, String> + Send + 'static,
    {
        if self.is_busy() || !self.confirmed || phrase != confirmation {
            return;
        }
        self.activity_language = language;
        let text = |key| crate::language::text(language, key);
        let running = text("association_restore_running");
        let mut activity = self.activity_tasks.begin(
            text("association_restore_title"),
            text("association_restore_nav"),
        );
        activity.progress(running, None, None, running);
        self.activity = Some(activity);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(restore(phrase));
        });
        self.receiver = Some(receiver);
        self.running = true;
        self.result = None;
        self.error = None;
        self.completed = None;
    }

    fn finish_activity(&mut self, status: OperationStatus, summary: impl Into<String>) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }
}

fn format_success_message(message: &str, language: crate::language::Language) -> String {
    let text = |key| crate::language::text(language, key);
    if let Some(error) = message.strip_prefix(NOTIFY_FAILED_PREFIX) {
        text("association_restore_notify_failed").replace("{error}", error)
    } else if message == "资源管理器默认关联已恢复，并已广播刷新通知。" {
        text("association_restore_success").to_owned()
    } else {
        message.to_owned()
    }
}

const NOTIFY_FAILED_PREFIX: &str = "资源管理器默认关联已恢复，但刷新通知失败：";
