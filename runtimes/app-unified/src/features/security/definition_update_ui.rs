use crate::{UnifiedApp, loading, material_card};
use app_core::definition_update::{
    DefenderUpdateOptions, UpdateDefinitionsResult, UpdateStepStatus,
};
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    skip_defender: bool,
    signature_source: String,
    unc_path: String,
    result: Option<UpdateDefinitionsResult>,
    error: Option<String>,
    pending_update: Option<Receiver<Result<UpdateDefinitionsResult, String>>>,
    pending_cancel: Option<Receiver<Result<(), String>>>,
    #[cfg(windows)]
    updater: app_integration::WindowsDefinitionUpdater,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            skip_defender: false,
            signature_source: "Default".to_owned(),
            unc_path: String::new(),
            result: None,
            error: None,
            pending_update: None,
            pending_cancel: None,
            #[cfg(windows)]
            updater: app_integration::WindowsDefinitionUpdater::default(),
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_update.is_some() || self.pending_cancel.is_some()
    }

    fn start_update(&mut self) {
        if self.is_running() {
            return;
        }
        let options = DefenderUpdateOptions {
            skip_signature_update: self.skip_defender,
            signature_source: self.signature_source.clone(),
            unc_path: (self.signature_source.eq_ignore_ascii_case("UNC")
                && !self.unc_path.trim().is_empty())
            .then(|| self.unc_path.clone()),
        };
        #[cfg(windows)]
        {
            use app_core::definition_update::DefinitionUpdater;
            let updater = self.updater.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = updater
                    .update_definitions(&options)
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_update = Some(receiver);
            self.result = None;
            self.error = None;
        }
        #[cfg(not(windows))]
        {
            let _ = options;
            self.error = Some(
                "Windows security definition updates are available only on Windows.".to_owned(),
            );
        }
    }

    fn start_cancel(&mut self) {
        if self.pending_update.is_none() || self.pending_cancel.is_some() {
            return;
        }
        #[cfg(windows)]
        {
            use app_core::definition_update::DefinitionUpdater;
            let updater = self.updater.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = updater.cancel_updates().map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_cancel = Some(receiver);
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let language = app.preferences.language;
    let text = |key| crate::language::text(language, key);
    let can_start = !app.security_operation_running();
    let operations = &mut app.definition_update_operations;
    ui.heading(text("definitions_title"));
    ui.label(text("definitions_description"));
    material_card(ui, app.theme, |ui| {
        ui.checkbox(
            &mut operations.skip_defender,
            text("definitions_skip_defender"),
        );
        egui::ComboBox::from_id_salt("all_security_signature_source")
            .selected_text(signature_source_label(
                &operations.signature_source,
                language,
            ))
            .show_ui(ui, |ui| {
                for source in ["Default", "UNC", "MMPC"] {
                    ui.selectable_value(
                        &mut operations.signature_source,
                        source.to_owned(),
                        signature_source_label(source, language),
                    );
                }
            });
        if operations.signature_source.eq_ignore_ascii_case("UNC") {
            ui.horizontal_wrapped(|ui| {
                ui.label(text("definitions_optional_unc_path"));
                ui.add(egui::TextEdit::singleline(&mut operations.unc_path).desired_width(320.0));
            });
        }
        ui.small(text("definitions_skip_advisory"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new(text("definitions_update")),
                )
                .clicked()
            {
                operations.start_update();
            }
            if ui
                .add_enabled(
                    operations.pending_update.is_some() && operations.pending_cancel.is_none(),
                    egui::Button::new(text("definitions_cancel")),
                )
                .clicked()
            {
                operations.start_cancel();
            }
        });
        if operations.pending_update.is_some() {
            loading(ui, text("definitions_updating"));
        }
        if operations.pending_cancel.is_some() {
            loading(ui, text("definitions_cancelling"));
        }
        if let Some(error) = &operations.error {
            ui.colored_label(app_material::error(), localize_fixed_error(error, language));
        }
        if let Some(result) = &operations.result {
            let color = match result.status {
                UpdateStepStatus::Success => app_material::success(),
                UpdateStepStatus::Partial => app_material::warning(),
                UpdateStepStatus::Failure | UpdateStepStatus::Cancelled => app_material::error(),
            };
            ui.colored_label(color, &result.message);
            ui.small(
                text("definitions_result_summary")
                    .replace("{status}", update_status_label(result.status, language))
                    .replace("{elapsed}", &result.elapsed_milliseconds.to_string())
                    .replace("{count}", &result.steps.len().to_string()),
            );
            for step in &result.steps {
                let color = match step.status {
                    UpdateStepStatus::Success => app_material::success(),
                    UpdateStepStatus::Partial => app_material::warning(),
                    UpdateStepStatus::Failure | UpdateStepStatus::Cancelled => {
                        app_material::error()
                    }
                };
                let component = component_label(&step.component, language);
                ui.colored_label(
                    color,
                    text("definitions_step_summary")
                        .replace("{component}", &component)
                        .replace("{status}", update_status_label(step.status, language)),
                );
                ui.small(&step.message);
                if let Some(detail) = &step.detail {
                    ui.small(detail);
                }
                if !step.output.trim().is_empty() {
                    let output = bounded_output(&step.output, 8_000, language);
                    ui.collapsing(
                        text("definitions_component_output").replace("{component}", &component),
                        |ui| {
                            ui.monospace(output);
                        },
                    );
                }
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let update_completion =
        poll_receiver(&app.definition_update_operations.pending_update, context);
    if let Some(result) = update_completion {
        let detail = {
            let operations = &mut app.definition_update_operations;
            operations.pending_update = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} step(s) · {}",
                        result.status.as_str(),
                        result.steps.len(),
                        result.message
                    );
                    operations.result = Some(result);
                    detail
                }
                Err(error) => {
                    operations.error = Some(error.clone());
                    error
                }
            }
        };
        app.record_automation_action("Windows Security Definition Update", "Windows", &detail);
    }
    if let Some(result) = poll_receiver(&app.definition_update_operations.pending_cancel, context) {
        let operations = &mut app.definition_update_operations;
        operations.pending_cancel = None;
        if let Err(error) = result {
            operations.error = Some(error);
        }
    }
}

fn poll_receiver<T>(
    receiver: &Option<Receiver<Result<T, String>>>,
    context: &egui::Context,
) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => Some(result),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(
            "Windows security definition update task stopped unexpectedly.".to_owned(),
        )),
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        None => None,
    }
}

fn bounded_output(value: &str, limit: usize, language: crate::language::Language) -> String {
    let mut output = value.chars().take(limit).collect::<String>();
    if value.chars().count() > limit {
        output.push('\n');
        output.push_str(crate::language::text(
            language,
            "definitions_output_truncated",
        ));
    }
    output
}

fn signature_source_label(source: &str, language: crate::language::Language) -> String {
    let key = match source {
        "Default" => Some("definitions_source_default"),
        "UNC" => Some("definitions_source_unc"),
        "MMPC" => Some("definitions_source_mmpc"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| source.to_owned())
}

fn update_status_label(
    status: UpdateStepStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        UpdateStepStatus::Success => "definitions_status_success",
        UpdateStepStatus::Partial => "definitions_status_partial",
        UpdateStepStatus::Failure => "definitions_status_failure",
        UpdateStepStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn component_label(component: &str, language: crate::language::Language) -> String {
    let key = match component {
        "ClamAVRuntimeUpdate" => Some("definitions_component_clamav_runtime"),
        "YaraXRuntimeUpdate" => Some("definitions_component_yarax_runtime"),
        "YaraXRulesUpdate" => Some("definitions_component_yarax_rules"),
        "ClamAVUpdate" => Some("definitions_component_clamav_signatures"),
        "DefenderSignatureUpdate" => Some("definitions_component_defender_signatures"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| component.to_owned())
}

fn localize_fixed_error<'a>(error: &'a str, language: crate::language::Language) -> &'a str {
    let key = match error {
        "Windows security definition updates are available only on Windows." => {
            "definitions_error_windows_only"
        }
        "Windows security definition update task stopped unexpectedly." => {
            "definitions_error_stopped"
        }
        _ => return error,
    };
    crate::language::text(language, key)
}
