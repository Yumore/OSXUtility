use crate::language::{self, Language};
use app_material::ThemeMode;
use eframe::egui;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MAX_RESOURCE_OUTPUT: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Scope {
    Project,
    #[default]
    Global,
}

impl Scope {
    fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Global => "global",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Project => "agent_resource_management_scope_project",
            Self::Global => "agent_resource_management_scope_global",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ResourceKind {
    #[default]
    Package,
    Skill,
    Extension,
}

impl ResourceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::Skill => "skill",
            Self::Extension => "extension",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Package => "agent_resource_management_kind_package",
            Self::Skill => "agent_resource_management_kind_skill",
            Self::Extension => "agent_resource_management_kind_extension",
        }
    }

    fn from_str(value: &str) -> Option<Self> {
        match value {
            "package" => Some(Self::Package),
            "skill" => Some(Self::Skill),
            "extension" => Some(Self::Extension),
            _ => None,
        }
    }

    fn directory(self) -> &'static str {
        match self {
            Self::Package => "packages",
            Self::Skill => "skills",
            Self::Extension => "extensions",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MutationKind {
    Install,
    Update,
    Reinstall,
    Remove,
    Recover,
}

impl MutationKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Reinstall => "reinstall",
            Self::Remove => "remove",
            Self::Recover => "recover",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Install => "agent_resource_management_install",
            Self::Update => "agent_resource_management_update",
            Self::Reinstall => "agent_resource_management_reinstall",
            Self::Remove => "agent_resource_management_remove",
            Self::Recover => "agent_resource_management_recover",
        }
    }

    fn needs_source(self) -> bool {
        matches!(self, Self::Install | Self::Update | Self::Reinstall)
    }

    fn needs_selected_resource(self) -> bool {
        matches!(self, Self::Update | Self::Reinstall | Self::Remove)
    }
}

#[derive(Clone)]
struct PendingMutation {
    operation: MutationKind,
    scope: Scope,
    cwd: PathBuf,
    kind: Option<ResourceKind>,
    name: Option<String>,
    source: Option<PathBuf>,
    version: Option<String>,
}

struct RunningOperation {
    receiver: Receiver<Result<Value, String>>,
    operation: String,
    refresh_after: bool,
}

#[derive(Default)]
pub(crate) struct AgentResourceManagementPanel {
    scope: Scope,
    project_root: Option<PathBuf>,
    kind: ResourceKind,
    name: String,
    version: String,
    source: Option<PathBuf>,
    resources: Vec<Value>,
    selected_identity: Option<String>,
    running: Option<RunningOperation>,
    pending: Option<PendingMutation>,
    notice: Option<Result<String, String>>,
}

impl AgentResourceManagementPanel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        self.poll(language);
        ui.add_space(8.0);
        crate::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_resource_management_title"));
            ui.label(language::text(
                language,
                "agent_resource_management_description",
            ));
            ui.small(language::text(
                language,
                "agent_resource_management_local_only",
            ));

            let previous_scope = self.scope;
            ui.add_enabled_ui(self.running.is_none(), |ui| {
                egui::ComboBox::from_id_salt("agent-resource-scope")
                    .selected_text(language::text(language, self.scope.label_key()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.scope,
                            Scope::Project,
                            language::text(language, Scope::Project.label_key()),
                        );
                        ui.selectable_value(
                            &mut self.scope,
                            Scope::Global,
                            language::text(language, Scope::Global.label_key()),
                        );
                    });
            });
            if previous_scope != self.scope {
                self.selected_identity = None;
                self.pending = None;
                self.source = None;
                self.resources.clear();
            }

            if self.scope == Scope::Project {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.running.is_none(),
                            egui::Button::new(language::text(
                                language,
                                "agent_resource_management_choose_project",
                            )),
                        )
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            match path.canonicalize() {
                                Ok(path) if path.to_str().is_some() => {
                                    self.project_root = Some(path);
                                    self.resources.clear();
                                    self.selected_identity = None;
                                    self.pending = None;
                                }
                                _ => {
                                    self.notice = Some(Err(language::text(
                                        language,
                                        "agent_resource_management_path_invalid",
                                    )
                                    .to_owned()));
                                }
                            }
                        }
                    }
                    if let Some(path) = &self.project_root {
                        ui.small(path.display().to_string());
                    } else {
                        ui.small(language::text(
                            language,
                            "agent_resource_management_project_required",
                        ));
                    }
                });
            }

            let scope_ready = self.scope == Scope::Global || self.project_root.is_some();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.running.is_none() && scope_ready && self.pending.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_resource_management_refresh",
                        )),
                    )
                    .clicked()
                {
                    self.refresh(language);
                }
                if ui
                    .add_enabled(
                        self.running.is_none() && scope_ready && self.pending.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_resource_management_recover",
                        )),
                    )
                    .clicked()
                {
                    self.review_mutation(MutationKind::Recover, language);
                }
            });

            ui.separator();
            if self.resources.is_empty() {
                ui.small(language::text(language, "agent_resource_management_empty"));
            } else {
                let selected = self.selected_identity.clone();
                let resources = self.resources.clone();
                egui::ScrollArea::vertical()
                    .id_salt("agent-resource-catalog")
                    .max_height(190.0)
                    .show(ui, |ui| {
                        for resource in &resources {
                            let identity = resource
                                .get("identity")
                                .and_then(Value::as_str)
                                .unwrap_or("?");
                            let kind = resource.get("kind").and_then(Value::as_str).unwrap_or("?");
                            let name = resource.get("name").and_then(Value::as_str).unwrap_or("?");
                            let version = resource
                                .get("version")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let kind_label = ResourceKind::from_str(kind)
                                .map(|kind| language::text(language, kind.label_key()))
                                .unwrap_or(kind);
                            let label = if version.is_empty() {
                                format!("{kind_label} · {name}")
                            } else {
                                format!("{kind_label} · {name} · {version}")
                            };
                            if ui
                                .add_enabled(
                                    self.running.is_none() && self.pending.is_none(),
                                    egui::Button::selectable(
                                        selected.as_deref() == Some(identity),
                                        label,
                                    ),
                                )
                                .clicked()
                            {
                                self.selected_identity = Some(identity.to_owned());
                                if let Some(parsed) = ResourceKind::from_str(kind) {
                                    self.kind = parsed;
                                }
                                self.name = name.to_owned();
                                self.version = version.to_owned();
                                self.source = None;
                            }
                        }
                    });
            }

            if let Some(resource) = self.selected_resource().cloned() {
                ui.separator();
                ui.strong(language::text(
                    language,
                    "agent_resource_management_selected",
                ));
                for field in ["ownership", "path", "source", "recordedDigest"] {
                    if let Some(value) = resource.get(field).and_then(Value::as_str) {
                        ui.small(format!("{field}: {value}"));
                    }
                }
                if let Some(diagnostics) = resource.get("diagnostics") {
                    ui.small(format!(
                        "{}: {diagnostics}",
                        language::text(language, "agent_resource_management_diagnostics")
                    ));
                }
                if ui
                    .add_enabled(
                        self.running.is_none() && self.pending.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_resource_management_inspect",
                        )),
                    )
                    .clicked()
                {
                    self.inspect_selected(language);
                }
            }

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_resource_management_kind"));
                ui.add_enabled_ui(self.running.is_none() && self.pending.is_none(), |ui| {
                    egui::ComboBox::from_id_salt("agent-resource-kind")
                        .selected_text(language::text(language, self.kind.label_key()))
                        .show_ui(ui, |ui| {
                            for kind in [
                                ResourceKind::Package,
                                ResourceKind::Skill,
                                ResourceKind::Extension,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut self.kind,
                                        kind,
                                        language::text(language, kind.label_key()),
                                    )
                                    .changed()
                                {
                                    self.source = None;
                                }
                            }
                        });
                });
                ui.label(language::text(language, "agent_resource_management_name"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .desired_width(150.0)
                        .hint_text("my-resource")
                        .interactive(self.running.is_none() && self.pending.is_none()),
                );
                ui.label(language::text(
                    language,
                    "agent_resource_management_version",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.version)
                        .desired_width(100.0)
                        .hint_text(language::text(
                            language,
                            "agent_resource_management_optional",
                        ))
                        .interactive(self.running.is_none() && self.pending.is_none()),
                );
            });

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.running.is_none() && scope_ready && self.pending.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_resource_management_choose_source",
                        )),
                    )
                    .clicked()
                {
                    self.source = if self.kind == ResourceKind::Extension {
                        rfd::FileDialog::new().pick_file()
                    } else {
                        rfd::FileDialog::new().pick_folder()
                    };
                }
                if let Some(path) = &self.source {
                    ui.small(path.display().to_string());
                }
                if ui
                    .add_enabled(
                        self.running.is_none() && scope_ready && self.pending.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_resource_management_install",
                        )),
                    )
                    .clicked()
                {
                    self.review_mutation(MutationKind::Install, language);
                }
                let has_selection = self.selected_resource().is_some();
                for operation in [
                    MutationKind::Update,
                    MutationKind::Reinstall,
                    MutationKind::Remove,
                ] {
                    if ui
                        .add_enabled(
                            self.running.is_none()
                                && scope_ready
                                && self.pending.is_none()
                                && has_selection,
                            egui::Button::new(language::text(language, operation.label_key())),
                        )
                        .clicked()
                    {
                        self.review_mutation(operation, language);
                    }
                }
            });

            if let Some(pending) = self.pending.as_ref() {
                ui.separator();
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_resource_management_confirmation"),
                );
                ui.label(format!(
                    "{} · {}",
                    language::text(language, pending.operation.label_key()),
                    language::text(language, pending.scope.label_key()),
                ));
                if let Some(root) = scope_root(pending) {
                    ui.small(format!(
                        "{}: {}",
                        language::text(language, "agent_resource_management_target"),
                        root.display(),
                    ));
                }
                if let Some(kind) = pending.kind {
                    ui.small(format!(
                        "{} · {}",
                        language::text(language, kind.label_key()),
                        pending.name.as_deref().unwrap_or(""),
                    ));
                    if let Some(path) = target_path(pending) {
                        ui.small(path.display().to_string());
                    }
                }
                if let Some(source) = &pending.source {
                    ui.small(format!(
                        "{}: {}",
                        language::text(language, "agent_resource_management_source"),
                        source.display(),
                    ));
                }
                if let Some(version) = pending.version.as_deref() {
                    ui.small(format!(
                        "{}: {version}",
                        language::text(language, "agent_resource_management_version"),
                    ));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.running.is_none(),
                            egui::Button::new(language::text(
                                language,
                                "agent_resource_management_confirm",
                            )),
                        )
                        .clicked()
                    {
                        let request = self.pending.take().expect("pending mutation exists");
                        self.execute_mutation(request);
                    }
                    if ui
                        .add_enabled(
                            self.running.is_none(),
                            egui::Button::new(language::text(
                                language,
                                "agent_resource_management_cancel",
                            )),
                        )
                        .clicked()
                    {
                        self.pending = None;
                    }
                });
            }

            if self.running.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(language::text(
                        language,
                        "agent_resource_management_running",
                    ));
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            if let Some(result) = self.notice.as_ref() {
                match result {
                    Ok(message) => {
                        ui.label(message);
                    }
                    Err(error) => {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, "agent_resource_management_error"),
                        );
                        ui.small(error);
                    }
                }
            }
        });
    }

    fn selected_resource(&self) -> Option<&Value> {
        let identity = self.selected_identity.as_deref()?;
        self.resources
            .iter()
            .find(|resource| resource.get("identity").and_then(Value::as_str) == Some(identity))
    }

    fn scope_cwd(&self) -> Option<PathBuf> {
        match self.scope {
            Scope::Project => self.project_root.clone(),
            Scope::Global => Some(
                self.project_root
                    .clone()
                    .or_else(|| std::env::current_dir().ok())?,
            ),
        }
    }

    fn refresh(&mut self, language: Language) {
        let Some(cwd) = self.scope_cwd() else {
            self.notice = Some(Err(language::text(
                language,
                "agent_resource_management_project_required",
            )
            .to_owned()));
            return;
        };
        self.notice = None;
        self.start_operation(
            vec![
                "list".to_owned(),
                "--scope".to_owned(),
                self.scope.as_str().to_owned(),
            ],
            cwd,
            "list",
            false,
        );
    }

    fn inspect_selected(&mut self, language: Language) {
        let Some((kind, name)) = self.selected_resource().and_then(|resource| {
            Some((
                resource.get("kind")?.as_str()?.to_owned(),
                resource.get("name")?.as_str()?.to_owned(),
            ))
        }) else {
            return;
        };
        let Some(cwd) = self.scope_cwd() else {
            self.notice = Some(Err(language::text(
                language,
                "agent_resource_management_project_required",
            )
            .to_owned()));
            return;
        };
        self.notice = None;
        self.start_operation(
            vec![
                "inspect".to_owned(),
                kind,
                name,
                "--scope".to_owned(),
                self.scope.as_str().to_owned(),
            ],
            cwd,
            "inspect",
            false,
        );
    }

    fn review_mutation(&mut self, operation: MutationKind, language: Language) {
        let Some(cwd) = self.scope_cwd() else {
            self.notice = Some(Err(language::text(
                language,
                "agent_resource_management_project_required",
            )
            .to_owned()));
            return;
        };
        if self.scope == Scope::Global && app_agent::cli::config::agent_dir().is_err() {
            self.notice = Some(Err(language::text(
                language,
                "agent_resource_management_scope_unavailable",
            )
            .to_owned()));
            return;
        }
        let selected = self.selected_resource();
        let kind = if operation == MutationKind::Recover {
            None
        } else {
            Some(self.kind)
        };
        let name = if operation == MutationKind::Recover {
            None
        } else {
            let name = self.name.trim();
            if name.is_empty() {
                self.notice = Some(Err(language::text(
                    language,
                    "agent_resource_management_name_required",
                )
                .to_owned()));
                return;
            }
            Some(name.to_owned())
        };
        if operation.needs_selected_resource() {
            let matches = selected.is_some_and(|resource| {
                resource.get("kind").and_then(Value::as_str) == kind.map(ResourceKind::as_str)
                    && resource.get("name").and_then(Value::as_str) == name.as_deref()
            });
            if !matches {
                self.notice = Some(Err(language::text(
                    language,
                    "agent_resource_management_select_existing",
                )
                .to_owned()));
                return;
            }
        }
        let source = if operation.needs_source() {
            let Some(source) = self.source.clone() else {
                self.notice = Some(Err(language::text(
                    language,
                    "agent_resource_management_source_required",
                )
                .to_owned()));
                return;
            };
            let Ok(source) = source.canonicalize() else {
                self.notice = Some(Err(language::text(
                    language,
                    "agent_resource_management_source_required",
                )
                .to_owned()));
                return;
            };
            if source.to_str().is_none() {
                self.notice = Some(Err(language::text(
                    language,
                    "agent_resource_management_path_invalid",
                )
                .to_owned()));
                return;
            }
            Some(source)
        } else {
            None
        };
        self.notice = None;
        self.pending = Some(PendingMutation {
            operation,
            scope: self.scope,
            cwd,
            kind,
            name,
            source,
            version: operation
                .needs_source()
                .then(|| self.version.trim().to_owned())
                .filter(|version| !version.is_empty()),
        });
    }

    fn execute_mutation(&mut self, mutation: PendingMutation) {
        let mut args = vec![mutation.operation.as_str().to_owned()];
        if let (Some(kind), Some(name)) = (mutation.kind, mutation.name) {
            args.push(kind.as_str().to_owned());
            args.push(name);
        }
        args.extend(["--scope".to_owned(), mutation.scope.as_str().to_owned()]);
        if let Some(source) = mutation.source {
            args.extend(["--path".to_owned(), source.to_string_lossy().into_owned()]);
        }
        if let Some(version) = mutation.version {
            args.extend(["--version".to_owned(), version]);
        }
        self.start_operation(args, mutation.cwd, mutation.operation.as_str(), true);
    }

    fn start_operation(
        &mut self,
        args: Vec<String>,
        cwd: PathBuf,
        operation: &str,
        refresh_after: bool,
    ) {
        let (sender, receiver) = mpsc::channel();
        self.running = Some(RunningOperation {
            receiver,
            operation: operation.to_owned(),
            refresh_after,
        });
        let _ = std::thread::Builder::new()
            .name("pi-rust-resource-management".to_owned())
            .spawn(move || {
                let result = run_resource_helper(&args, &cwd);
                let _ = sender.send(result);
            });
    }

    fn poll(&mut self, language: Language) {
        let received = match self
            .running
            .as_ref()
            .map(|running| running.receiver.try_recv())
        {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Empty)) | None => None,
            Some(Err(TryRecvError::Disconnected)) => Some(Err(language::text(
                language,
                "agent_resource_management_worker_failed",
            )
            .to_owned())),
        };
        let Some(result) = received else {
            return;
        };
        let running = self.running.take().expect("operation receiver exists");
        let should_refresh = running.refresh_after && result.is_ok();
        match &result {
            Ok(value) if running.operation == "list" => {
                let Some(resources) = value
                    .get("data")
                    .and_then(|data| data.get("resources"))
                    .and_then(Value::as_array)
                    .cloned()
                else {
                    self.notice = Some(Err(language::text(
                        language,
                        "agent_resource_management_response_invalid",
                    )
                    .to_owned()));
                    return;
                };
                self.resources = resources;
                if self.selected_identity.as_deref().is_some_and(|identity| {
                    !self.resources.iter().any(|resource| {
                        resource.get("identity").and_then(Value::as_str) == Some(identity)
                    })
                }) {
                    self.selected_identity = None;
                }
            }
            Ok(value) => {
                let operation = value
                    .get("operation")
                    .and_then(Value::as_str)
                    .unwrap_or("resource");
                let raw_details = value.get("data").map(Value::to_string).unwrap_or_default();
                let details = if raw_details.chars().count() > 4096 {
                    format!("{}…", raw_details.chars().take(4096).collect::<String>())
                } else {
                    raw_details
                };
                self.notice = Some(Ok(format!(
                    "{}: {operation} {details}",
                    language::text(language, "agent_resource_management_succeeded")
                )));
            }
            Err(error) => self.notice = Some(Err(error.clone())),
        }
        if should_refresh {
            let Some(cwd) = self.scope_cwd() else {
                return;
            };
            self.start_operation(
                vec![
                    "list".to_owned(),
                    "--scope".to_owned(),
                    self.scope.as_str().to_owned(),
                ],
                cwd,
                "list",
                false,
            );
        }
    }
}

fn target_path(mutation: &PendingMutation) -> Option<PathBuf> {
    let root = scope_root(mutation)?;
    let kind = mutation.kind?;
    let name = mutation.name.as_deref()?;
    let leaf = if kind == ResourceKind::Extension {
        format!("{name}.{}", std::env::consts::DLL_EXTENSION)
    } else {
        name.to_owned()
    };
    Some(root.join(kind.directory()).join(leaf))
}

fn scope_root(mutation: &PendingMutation) -> Option<PathBuf> {
    match mutation.scope {
        Scope::Project => Some(mutation.cwd.join(".rpi")),
        Scope::Global => app_agent::cli::config::agent_dir().ok(),
    }
}

fn run_resource_helper(args: &[String], cwd: &Path) -> Result<Value, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let output = Command::new(executable)
        .arg("--internal-rpi-resource-manager")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("could not start pi-rust resource helper: {error}"))?;
    if output.stdout.len() > MAX_RESOURCE_OUTPUT {
        return Err("pi-rust resource helper exceeded the 256 KiB response limit".to_owned());
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "pi-rust resource helper returned an invalid JSON response".to_owned())?;
    if value.get("version").and_then(Value::as_u64) != Some(1)
        || value.get("success").and_then(Value::as_bool).is_none()
    {
        return Err("pi-rust resource helper returned an unsupported response".to_owned());
    }
    if !output.status.success() || value["success"] != Value::Bool(true) {
        return Err(value
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| "pi-rust resource operation failed".to_owned()));
    }
    Ok(value)
}
