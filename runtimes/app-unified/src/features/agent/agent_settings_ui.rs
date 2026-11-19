use crate::language::{self, Language};
use app_agent::ai::Model;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use zeroize::{Zeroize, Zeroizing};

const API_KEY_FIELD_ID: &str = "agent_api_key";
const HTTP_PROXY_FIELD_ID: &str = "agent_http_proxy";

#[derive(Clone, Copy)]
enum Action {
    SaveDefault,
    SaveDefaultThinkingLevel,
    SaveThinkingBudgets,
    SaveHttpIdleTimeout,
    SaveHttpProxy,
    SaveShellCommandPrefix,
    SaveDefaultTools,
    SaveCdnBaseUrl,
    SaveRetrySettings,
    SaveCompactionSettings,
    SaveStreamIdleTimeout,
    SaveQueueModes,
    SaveDoubleEscapeAction,
    SaveResourceDirs,
    SaveCredential,
    RemoveCredential,
    SaveProvider,
    RemoveProvider,
    InstallExtensionPackage,
    UpdateExtensionPackage,
    UninstallExtensionPackage,
    ApproveExtension,
    RevokeExtension,
}

#[derive(Default)]
pub(crate) struct AgentSettingsPanel {
    loaded: bool,
    loading: Option<Receiver<Result<LoadedSettings, String>>>,
    selected_model: Option<(String, String)>,
    default_thinking_level: Option<String>,
    thinking_budget_minimal: String,
    thinking_budget_low: String,
    thinking_budget_medium: String,
    thinking_budget_high: String,
    thinking_budget_xhigh: String,
    thinking_budget_max: String,
    thinking_budgets_form_error: Option<String>,
    retry_enabled: bool,
    retry_max_retries: String,
    retry_base_delay_ms: String,
    retry_max_agent_delay_ms: String,
    retry_form_error: Option<String>,
    compaction_enabled: bool,
    compaction_reserve_tokens: String,
    compaction_keep_recent_tokens: String,
    compaction_form_error: Option<String>,
    stream_idle_timeout_use_default: bool,
    stream_idle_timeout_seconds: String,
    stream_idle_timeout_form_error: Option<String>,
    user_preferences_loaded: bool,
    request_timeout_seconds: String,
    request_timeout_form_error: Option<String>,
    request_timeout_notice: Option<Result<(), String>>,
    session_errors: Vec<(&'static str, String)>,
    pi_no_skills: bool,
    pi_no_prompt_templates: bool,
    pi_no_context_files: bool,
    pi_no_themes: bool,
    resource_discovery_notice: Option<Result<(), String>>,
    system_prompt_override: String,
    system_prompt_override_form_error: Option<String>,
    system_prompt_override_notice: Option<Result<(), String>>,
    appended_system_prompt: String,
    appended_system_prompt_form_error: Option<String>,
    appended_system_prompt_notice: Option<Result<(), String>>,
    http_idle_timeout_use_default: bool,
    http_idle_timeout_ms: String,
    http_idle_timeout_form_error: Option<String>,
    http_proxy: String,
    http_proxy_visible: bool,
    http_proxy_form_error: Option<String>,
    shell_command_prefix: String,
    shell_command_prefix_form_error: Option<String>,
    default_tools_follow_upstream_default: bool,
    default_tools_selected: BTreeSet<String>,
    default_tools_unmodeled: Vec<String>,
    cdn_base_url: String,
    cdn_base_url_form_error: Option<String>,
    steering_mode: Option<app_agent::cli::settings::QueueModeSetting>,
    follow_up_mode: Option<app_agent::cli::settings::QueueModeSetting>,
    double_escape_action: String,
    skill_dirs: Vec<String>,
    prompt_dirs: Vec<String>,
    resource_dirs_dirty: bool,
    providers_with_credentials: BTreeSet<String>,
    selected_provider: String,
    api_key: String,
    configured_providers: Vec<app_agent::ConfiguredProvider>,
    selected_configured_provider: Option<String>,
    pending_provider_selection: Option<String>,
    pending_provider_removal_target: Option<String>,
    pending_provider_removal: Option<String>,
    pending_credential_provider_target: Option<String>,
    credential_provider_target_unavailable: bool,
    pending_credential_removal_target: Option<String>,
    credential_removal_target_unavailable: bool,
    provider_form: app_agent::ConfiguredProvider,
    provider_context_window: String,
    provider_max_tokens: String,
    provider_form_error: Option<String>,
    settings_changed: bool,
    action: Option<Receiver<Result<Action, String>>>,
    notice: Option<Result<Action, String>>,
    provider_probe: Option<
        Receiver<(
            String,
            Result<app_agent::cli::provider_probe::ProviderProbeResult, String>,
        )>,
    >,
    provider_probe_name: Option<String>,
    provider_probe_notice: Option<(
        String,
        Result<app_agent::cli::provider_probe::ProviderProbeResult, String>,
    )>,
    native_extensions: Vec<app_agent::NativeExtension>,
    native_extensions_error: bool,
    pending_native_extension: Option<app_agent::NativeExtension>,
    native_packages: Vec<app_agent::NativeExtensionPackage>,
    native_packages_error: bool,
    package_name: String,
    package_version: String,
    package_repository: String,
    package_cdn_base_url: String,
    package_cdn_base_url_form_error: Option<String>,
    package_build_from_source: bool,
    package_local_path: Option<PathBuf>,
    pending_package_action: Option<PendingExtensionPackageAction>,
    package_update_check: Option<Receiver<(String, Result<Option<String>, String>)>>,
    package_update_name: Option<String>,
    package_update_results: std::collections::BTreeMap<String, Result<Option<String>, String>>,
    resource_management: crate::agent_resource_management_ui::AgentResourceManagementPanel,
}

struct LoadedSettings {
    default_model: Option<(String, String)>,
    default_thinking_level: Option<String>,
    thinking_budgets: app_agent::ai::ThinkingBudgets,
    retry_enabled: bool,
    retry_max_retries: u32,
    retry_base_delay_ms: u64,
    retry_max_agent_delay_ms: u64,
    compaction_enabled: bool,
    compaction_reserve_tokens: i64,
    compaction_keep_recent_tokens: i64,
    stream_idle_timeout: Option<u64>,
    http_idle_timeout: Option<serde_json::Value>,
    http_idle_timeout_ms: Option<i64>,
    http_proxy: Zeroizing<Option<String>>,
    shell_command_prefix: Option<String>,
    default_tools: Option<Vec<String>>,
    cdn_base_url: Option<String>,
    steering_mode: app_agent::cli::settings::QueueModeSetting,
    follow_up_mode: app_agent::cli::settings::QueueModeSetting,
    double_escape_action: String,
    skill_dirs: Vec<String>,
    prompt_dirs: Vec<String>,
    providers_with_credentials: BTreeSet<String>,
    configured_providers: Vec<app_agent::ConfiguredProvider>,
    native_extensions: Vec<app_agent::NativeExtension>,
    native_extensions_error: bool,
    native_packages: Vec<app_agent::NativeExtensionPackage>,
    native_packages_error: bool,
}

#[derive(Clone, Copy)]
enum ResourcePathKind {
    Skill,
    PromptDirectory,
    PromptFile,
}

#[derive(Clone)]
enum PendingExtensionPackageAction {
    Install {
        name: String,
        version: Option<String>,
        repository: Option<String>,
        cdn_base_url: Option<String>,
        build_from_source: bool,
        local_path: Option<PathBuf>,
    },
    Update {
        name: String,
        version: String,
        cdn_base_url: Option<String>,
    },
    Uninstall {
        name: String,
    },
}

fn nonempty_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_optional_budget(value: &str) -> Result<Option<u64>, ()> {
    let value = value.trim();
    if value.is_empty() {
        Ok(None)
    } else {
        value.parse::<u64>().map(Some).map_err(|_| ())
    }
}

fn optional_budget_text(value: Option<u64>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

fn http_idle_timeout_text(raw: Option<&serde_json::Value>, parsed_ms: Option<i64>) -> String {
    parsed_ms
        .map(|value| value.to_string())
        .or_else(|| {
            raw.map(|value| match value {
                serde_json::Value::String(value) => value.clone(),
                value => value.to_string(),
            })
        })
        .unwrap_or_else(|| "300000".to_owned())
}

fn valid_http_proxy_url(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.len() > 2048 || value.chars().any(char::is_control) {
        return false;
    }
    let mut environment = HashMap::from([("https_proxy".to_owned(), value.to_owned())]);
    let result = app_agent::ai::http::client_builder_for(
        "https://proxy-validation.invalid/",
        None,
        Some(&environment),
    );
    for value in environment.values_mut() {
        value.zeroize();
    }
    match result {
        Ok(builder) => {
            drop(builder);
            true
        }
        Err(mut error) => {
            error.zeroize();
            false
        }
    }
}

fn valid_shell_command_prefix(value: &str) -> bool {
    !value.contains('\0')
}

fn default_thinking_options() -> [(&'static str, &'static str); 7] {
    [
        ("off", "agent_chat_thinking_off"),
        ("minimal", "agent_chat_thinking_minimal"),
        ("low", "agent_chat_thinking_low"),
        ("medium", "agent_chat_thinking_medium"),
        ("high", "agent_chat_thinking_high"),
        ("xhigh", "agent_chat_thinking_xhigh"),
        ("max", "agent_chat_thinking_max"),
    ]
}

fn thinking_level_setting_value(level: app_agent::ai::types::ThinkingLevel) -> &'static str {
    use app_agent::ai::types::ThinkingLevel;
    match level {
        ThinkingLevel::Off => "off",
        ThinkingLevel::Minimal => "minimal",
        ThinkingLevel::Low => "low",
        ThinkingLevel::Medium => "medium",
        ThinkingLevel::High => "high",
        ThinkingLevel::Xhigh => "xhigh",
        ThinkingLevel::Max => "max",
    }
}

fn default_thinking_label(value: Option<&str>, language: Language) -> String {
    let Some(value) = value else {
        return language::text(language, "agent_settings_thinking_provider_default").to_owned();
    };
    default_thinking_options()
        .into_iter()
        .find(|(option, _)| option.eq_ignore_ascii_case(value))
        .map(|(_, key)| language::text(language, key).to_owned())
        .unwrap_or_else(|| {
            language::text(language, "agent_settings_unknown_thinking_level")
                .replace("{level}", value)
        })
}

fn queue_mode_options() -> [app_agent::cli::settings::QueueModeSetting; 2] {
    [
        app_agent::cli::settings::QueueModeSetting::OneAtATime,
        app_agent::cli::settings::QueueModeSetting::All,
    ]
}

fn queue_mode_label(
    language: Language,
    mode: Option<app_agent::cli::settings::QueueModeSetting>,
) -> String {
    let key = match mode {
        Some(app_agent::cli::settings::QueueModeSetting::All) => "agent_settings_queue_mode_all",
        Some(app_agent::cli::settings::QueueModeSetting::OneAtATime) => {
            "agent_settings_queue_mode_one_at_a_time"
        }
        None => "agent_settings_queue_mode_one_at_a_time",
    };
    language::text(language, key).to_owned()
}

fn double_escape_action_label(language: Language, action: &str) -> String {
    let key = match action {
        "tree" => "agent_settings_double_escape_tree",
        "fork" => "agent_settings_double_escape_fork",
        "none" => "agent_settings_double_escape_none",
        _ => {
            return language::text(language, "agent_settings_double_escape_unknown")
                .replace("{action}", action)
        }
    };
    language::text(language, key).to_owned()
}

fn package_action_summary(action: &PendingExtensionPackageAction, language: Language) -> String {
    match action {
        PendingExtensionPackageAction::Install {
            name,
            version,
            repository,
            cdn_base_url,
            build_from_source,
            local_path,
        } => {
            if let Some(path) = local_path {
                let name = if name.trim().is_empty() {
                    language::text(language, "agent_settings_extension_package_manifest_name")
                } else {
                    name
                };
                return language::text(language, "agent_settings_extension_package_local_summary")
                    .replace("{path}", &path.display().to_string())
                    .replace("{name}", name);
            }
            let key = if *build_from_source {
                "agent_settings_extension_package_build_summary"
            } else {
                "agent_settings_extension_package_install_summary"
            };
            language::text(language, key)
                .replace("{name}", name)
                .replace("{version}", version.as_deref().unwrap_or("latest"))
                .replace("{repository}", repository.as_deref().unwrap_or("default"))
                .replace("{cdn}", cdn_base_url.as_deref().unwrap_or("inherited"))
        }
        PendingExtensionPackageAction::Update {
            name,
            version,
            cdn_base_url,
        } => language::text(language, "agent_settings_extension_package_update_summary")
            .replace("{name}", name)
            .replace("{version}", version)
            .replace("{cdn}", cdn_base_url.as_deref().unwrap_or("inherited")),
        PendingExtensionPackageAction::Uninstall { name } => language::text(
            language,
            "agent_settings_extension_package_uninstall_summary",
        )
        .replace("{name}", name),
    }
}

impl AgentSettingsPanel {
    pub(crate) fn request_provider_removal(&mut self, provider_id: String) {
        self.pending_provider_removal_target = Some(provider_id);
        self.notice = None;
    }

    pub(crate) fn request_credential_provider(&mut self, provider_id: String) {
        self.pending_credential_provider_target = Some(provider_id);
        self.pending_credential_removal_target = None;
        self.credential_provider_target_unavailable = false;
        self.credential_removal_target_unavailable = false;
        self.notice = None;
    }

    pub(crate) fn request_credential_removal(&mut self, provider_id: String) {
        self.pending_credential_removal_target = Some(provider_id);
        self.pending_credential_provider_target = None;
        self.credential_removal_target_unavailable = false;
        self.credential_provider_target_unavailable = false;
        self.notice = None;
    }

    pub(crate) fn take_session_errors(&mut self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut self.session_errors)
    }

    fn record_save_error(&mut self, context: &'static str, result: &Result<(), String>) {
        if let Err(error) = result {
            self.session_errors.push((context, error.clone()));
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        models: &[Model],
        preferences: &mut crate::user_preferences::UserPreferences,
    ) {
        if !self.user_preferences_loaded {
            self.request_timeout_seconds = preferences
                .pi_request_timeout_seconds
                .map(|seconds| seconds.to_string())
                .unwrap_or_default();
            self.system_prompt_override = preferences
                .pi_system_prompt_override
                .clone()
                .unwrap_or_default();
            self.appended_system_prompt = preferences.pi_system_prompt.clone().unwrap_or_default();
            self.pi_no_skills = preferences.pi_no_skills;
            self.pi_no_prompt_templates = preferences.pi_no_prompt_templates;
            self.pi_no_context_files = preferences.pi_no_context_files;
            self.pi_no_themes = preferences.pi_no_themes;
            self.user_preferences_loaded = true;
        }
        self.poll();
        self.poll_provider_probe();
        self.apply_pending_provider_removal_target(language);
        if self.package_update_check.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.loaded && self.loading.is_none() {
            self.load();
        }
        if let Some(receiver) = self.loading.as_ref() {
            match receiver.try_recv() {
                Ok(Ok(settings)) => {
                    self.selected_model = settings.default_model;
                    self.default_thinking_level = settings.default_thinking_level;
                    self.thinking_budget_minimal =
                        optional_budget_text(settings.thinking_budgets.minimal);
                    self.thinking_budget_low = optional_budget_text(settings.thinking_budgets.low);
                    self.thinking_budget_medium =
                        optional_budget_text(settings.thinking_budgets.medium);
                    self.thinking_budget_high =
                        optional_budget_text(settings.thinking_budgets.high);
                    self.thinking_budget_xhigh =
                        optional_budget_text(settings.thinking_budgets.xhigh);
                    self.thinking_budget_max = optional_budget_text(settings.thinking_budgets.max);
                    self.thinking_budgets_form_error = None;
                    self.retry_enabled = settings.retry_enabled;
                    self.retry_max_retries = settings.retry_max_retries.to_string();
                    self.retry_base_delay_ms = settings.retry_base_delay_ms.to_string();
                    self.retry_max_agent_delay_ms = settings.retry_max_agent_delay_ms.to_string();
                    self.retry_form_error = None;
                    self.compaction_enabled = settings.compaction_enabled;
                    self.compaction_reserve_tokens = settings.compaction_reserve_tokens.to_string();
                    self.compaction_keep_recent_tokens =
                        settings.compaction_keep_recent_tokens.to_string();
                    self.compaction_form_error = None;
                    self.stream_idle_timeout_use_default = settings.stream_idle_timeout.is_none();
                    self.stream_idle_timeout_seconds =
                        settings.stream_idle_timeout.unwrap_or(300).to_string();
                    self.stream_idle_timeout_form_error = None;
                    self.http_idle_timeout_use_default = settings.http_idle_timeout.is_none();
                    self.http_idle_timeout_ms = http_idle_timeout_text(
                        settings.http_idle_timeout.as_ref(),
                        settings.http_idle_timeout_ms,
                    );
                    self.http_idle_timeout_form_error = None;
                    self.http_proxy = settings
                        .http_proxy
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned();
                    self.http_proxy_visible = false;
                    self.http_proxy_form_error = None;
                    self.shell_command_prefix = settings.shell_command_prefix.unwrap_or_default();
                    self.shell_command_prefix_form_error = None;
                    let available_default_tools = app_agent::builtin_chat_tool_names();
                    self.default_tools_follow_upstream_default = settings.default_tools.is_none();
                    self.default_tools_selected = settings
                        .default_tools
                        .as_ref()
                        .map(|tools| {
                            tools
                                .iter()
                                .filter(|tool| available_default_tools.contains(&tool.as_str()))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_else(|| {
                            available_default_tools
                                .iter()
                                .map(|tool| (*tool).to_owned())
                                .collect()
                        });
                    self.default_tools_unmodeled = settings
                        .default_tools
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|tool| !available_default_tools.contains(&tool.as_str()))
                        .collect();
                    self.cdn_base_url = settings.cdn_base_url.unwrap_or_default();
                    self.cdn_base_url_form_error = None;
                    self.steering_mode = Some(settings.steering_mode);
                    self.follow_up_mode = Some(settings.follow_up_mode);
                    self.double_escape_action = settings.double_escape_action.to_ascii_lowercase();
                    self.skill_dirs = settings.skill_dirs;
                    self.prompt_dirs = settings.prompt_dirs;
                    self.resource_dirs_dirty = false;
                    self.providers_with_credentials = settings.providers_with_credentials;
                    let selected_id = self
                        .selected_configured_provider
                        .take()
                        .filter(|id| settings.configured_providers.iter().any(|p| &p.id == id))
                        .or_else(|| settings.configured_providers.first().map(|p| p.id.clone()));
                    self.configured_providers = settings.configured_providers;
                    self.native_extensions = settings.native_extensions;
                    self.native_extensions_error = settings.native_extensions_error;
                    self.native_packages = settings.native_packages;
                    self.native_packages_error = settings.native_packages_error;
                    self.select_configured_provider(selected_id);
                    self.loading = None;
                    self.loaded = true;
                    self.apply_pending_provider_removal_target(language);
                }
                Ok(Err(error)) => {
                    self.loading = None;
                    self.loaded = true;
                    if self.pending_provider_removal_target.take().is_some() {
                        self.select_configured_provider(None);
                    }
                    self.notice = Some(Err(error));
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.loaded = true;
                    if self.pending_provider_removal_target.take().is_some() {
                        self.select_configured_provider(None);
                    }
                    self.notice = Some(Err("Settings worker stopped unexpectedly.".to_owned()));
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        ui.heading(language::text(language, "agent_settings_title"));
        ui.label(language::text(language, "agent_settings_description"));
        if self.loading.is_some() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_catalog_loading"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }

        ui.add_space(12.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_default_model"));
            let selected_label = self
                .selected_model
                .as_ref()
                .and_then(|(provider, id)| {
                    models
                        .iter()
                        .find(|model| &model.provider == provider && &model.id == id)
                        .map(|model| format!("{} · {}/{}", model.name, provider, id))
                })
                .or_else(|| {
                    self.selected_model
                        .as_ref()
                        .map(|(provider, id)| format!("{provider}/{id}"))
                })
                .unwrap_or_else(|| {
                    language::text(language, "agent_settings_no_default").to_owned()
                });
            egui::ComboBox::from_id_salt("agent_default_model")
                .selected_text(selected_label)
                .show_ui(ui, |ui| {
                    for model in models {
                        ui.selectable_value(
                            &mut self.selected_model,
                            Some((model.provider.clone(), model.id.clone())),
                            format!("{} · {}/{}", model.name, model.provider, model.id),
                        );
                    }
                });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.selected_model.is_some() && self.action.is_none(),
                    egui::Button::new(language::text(language, "agent_settings_save_default")),
                )
                .clicked()
            {
                if let Some((provider, model)) = self.selected_model.clone() {
                    self.save_default(provider, model);
                }
            }
        });

        let supported_thinking_levels = self.selected_model.as_ref().and_then(|(provider, id)| {
            models
                .iter()
                .find(|model| &model.provider == provider && &model.id == id)
                .map(Model::supported_thinking_levels)
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_resource_discovery",
            ));
            ui.label(language::text(
                language,
                "agent_settings_resource_discovery_description",
            ));
            let mut toggles_changed = false;
            toggles_changed |= ui
                .checkbox(
                    &mut self.pi_no_skills,
                    language::text(language, "agent_settings_disable_skills"),
                )
                .changed();
            toggles_changed |= ui
                .checkbox(
                    &mut self.pi_no_prompt_templates,
                    language::text(language, "agent_settings_disable_prompt_templates"),
                )
                .changed();
            toggles_changed |= ui
                .checkbox(
                    &mut self.pi_no_context_files,
                    language::text(language, "agent_settings_disable_context_files"),
                )
                .changed();
            toggles_changed |= ui
                .checkbox(
                    &mut self.pi_no_themes,
                    language::text(language, "agent_settings_disable_custom_themes"),
                )
                .changed();
            if toggles_changed {
                self.resource_discovery_notice = None;
            }
            if let Some(Err(error)) = self.resource_discovery_notice.as_ref() {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_resource_discovery_save_error"),
                )
                .on_hover_text(error);
            } else if self
                .resource_discovery_notice
                .as_ref()
                .is_some_and(Result::is_ok)
            {
                ui.label(language::text(
                    language,
                    "agent_settings_resource_discovery_saved",
                ));
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_resource_discovery",
                    )),
                )
                .clicked()
            {
                let previous = preferences.clone();
                let changed = previous.pi_no_skills != self.pi_no_skills
                    || previous.pi_no_prompt_templates != self.pi_no_prompt_templates
                    || previous.pi_no_context_files != self.pi_no_context_files
                    || previous.pi_no_themes != self.pi_no_themes;
                preferences.pi_no_skills = self.pi_no_skills;
                preferences.pi_no_prompt_templates = self.pi_no_prompt_templates;
                preferences.pi_no_context_files = self.pi_no_context_files;
                preferences.pi_no_themes = self.pi_no_themes;
                let save_result = preferences.save();
                self.record_save_error("Save Agent resource discovery preferences", &save_result);
                self.resource_discovery_notice = Some(match save_result {
                    Ok(()) => {
                        self.settings_changed |= changed;
                        Ok(())
                    }
                    Err(error) => {
                        *preferences = previous;
                        Err(error)
                    }
                });
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_system_prompt_override",
            ));
            ui.label(language::text(
                language,
                "agent_settings_system_prompt_override_description",
            ));
            let response = ui.add(
                egui::TextEdit::multiline(&mut self.system_prompt_override)
                    .desired_rows(5)
                    .hint_text(language::text(
                        language,
                        "agent_settings_system_prompt_override_hint",
                    )),
            );
            if response.changed() {
                self.system_prompt_override_form_error = None;
                self.system_prompt_override_notice = None;
            }
            ui.small(
                language::text(language, "agent_settings_system_prompt_override_bytes")
                    .replace("{bytes}", &self.system_prompt_override.len().to_string())
                    .replace(
                        "{limit}",
                        &crate::user_preferences::MAX_PI_SYSTEM_PROMPT_BYTES.to_string(),
                    ),
            );
            if let Some(error) = self.system_prompt_override_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(Err(error)) = self.system_prompt_override_notice.as_ref() {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_system_prompt_override_save_error"),
                )
                .on_hover_text(error);
            } else if self
                .system_prompt_override_notice
                .as_ref()
                .is_some_and(Result::is_ok)
            {
                ui.label(language::text(
                    language,
                    "agent_settings_system_prompt_override_saved",
                ));
            }
            ui.add_space(8.0);
            if ui
                .button(language::text(
                    language,
                    "agent_settings_save_system_prompt_override",
                ))
                .clicked()
            {
                let prompt = if self.system_prompt_override.trim().is_empty() {
                    Some(None)
                } else if self.system_prompt_override.len()
                    <= crate::user_preferences::MAX_PI_SYSTEM_PROMPT_BYTES
                    && !self.system_prompt_override.contains('\0')
                {
                    Some(Some(self.system_prompt_override.clone()))
                } else {
                    None
                };
                if let Some(prompt) = prompt {
                    self.system_prompt_override_form_error = None;
                    let previous = preferences.clone();
                    let prompt_changed = previous.pi_system_prompt_override != prompt;
                    preferences.pi_system_prompt_override = prompt;
                    let save_result = preferences.save();
                    self.record_save_error("Save Agent system prompt preferences", &save_result);
                    self.system_prompt_override_notice = Some(match save_result {
                        Ok(()) => {
                            self.settings_changed |= prompt_changed;
                            Ok(())
                        }
                        Err(error) => {
                            *preferences = previous;
                            Err(error)
                        }
                    });
                } else {
                    self.system_prompt_override_notice = None;
                    self.system_prompt_override_form_error = Some(
                        language::text(language, "agent_settings_system_prompt_override_error")
                            .to_owned(),
                    );
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_appended_system_prompt",
            ));
            ui.label(language::text(
                language,
                "agent_settings_appended_system_prompt_description",
            ));
            let response = ui.add(
                egui::TextEdit::multiline(&mut self.appended_system_prompt)
                    .desired_rows(5)
                    .hint_text(language::text(
                        language,
                        "agent_settings_appended_system_prompt_hint",
                    )),
            );
            if response.changed() {
                self.appended_system_prompt_form_error = None;
                self.appended_system_prompt_notice = None;
            }
            ui.small(
                language::text(language, "agent_settings_appended_system_prompt_bytes")
                    .replace("{bytes}", &self.appended_system_prompt.len().to_string())
                    .replace(
                        "{limit}",
                        &crate::user_preferences::MAX_PI_SYSTEM_PROMPT_BYTES.to_string(),
                    ),
            );
            if let Some(error) = self.appended_system_prompt_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(Err(error)) = self.appended_system_prompt_notice.as_ref() {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_appended_system_prompt_save_error"),
                )
                .on_hover_text(error);
            } else if self
                .appended_system_prompt_notice
                .as_ref()
                .is_some_and(Result::is_ok)
            {
                ui.label(language::text(
                    language,
                    "agent_settings_appended_system_prompt_saved",
                ));
            }
            ui.add_space(8.0);
            if ui
                .button(language::text(
                    language,
                    "agent_settings_save_appended_system_prompt",
                ))
                .clicked()
            {
                let prompt = if self.appended_system_prompt.trim().is_empty() {
                    Some(None)
                } else if self.appended_system_prompt.len()
                    <= crate::user_preferences::MAX_PI_SYSTEM_PROMPT_BYTES
                    && !self.appended_system_prompt.contains('\0')
                {
                    Some(Some(self.appended_system_prompt.clone()))
                } else {
                    None
                };
                if let Some(prompt) = prompt {
                    self.appended_system_prompt_form_error = None;
                    let previous = preferences.clone();
                    let prompt_changed = previous.pi_system_prompt != prompt;
                    preferences.pi_system_prompt = prompt;
                    let save_result = preferences.save();
                    self.record_save_error("Save Agent appended prompt preferences", &save_result);
                    self.appended_system_prompt_notice = Some(match save_result {
                        Ok(()) => {
                            self.settings_changed |= prompt_changed;
                            Ok(())
                        }
                        Err(error) => {
                            *preferences = previous;
                            Err(error)
                        }
                    });
                } else {
                    self.appended_system_prompt_notice = None;
                    self.appended_system_prompt_form_error = Some(
                        language::text(language, "agent_settings_appended_system_prompt_error")
                            .to_owned(),
                    );
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_default_thinking_level",
            ));
            ui.label(language::text(
                language,
                "agent_settings_default_thinking_level_description",
            ));
            egui::ComboBox::from_id_salt("agent_default_thinking_level")
                .selected_text(default_thinking_label(
                    self.default_thinking_level.as_deref(),
                    language,
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.default_thinking_level,
                        None,
                        language::text(language, "agent_settings_thinking_provider_default"),
                    );
                    for (value, label_key) in default_thinking_options() {
                        if supported_thinking_levels.as_ref().is_some_and(|levels| {
                            !levels
                                .iter()
                                .any(|level| thinking_level_setting_value(*level) == value)
                        }) {
                            continue;
                        }
                        ui.selectable_value(
                            &mut self.default_thinking_level,
                            Some(value.to_owned()),
                            language::text(language, label_key),
                        );
                    }
                });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_default_thinking_level",
                    )),
                )
                .clicked()
            {
                self.save_default_thinking_level(self.default_thinking_level.clone());
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_thinking_budgets"));
            ui.label(language::text(
                language,
                "agent_settings_thinking_budgets_description",
            ));
            egui::Grid::new("agent_thinking_budgets_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    for (label_key, value) in [
                        (
                            "agent_settings_thinking_budget_minimal",
                            &mut self.thinking_budget_minimal,
                        ),
                        (
                            "agent_settings_thinking_budget_low",
                            &mut self.thinking_budget_low,
                        ),
                        (
                            "agent_settings_thinking_budget_medium",
                            &mut self.thinking_budget_medium,
                        ),
                        (
                            "agent_settings_thinking_budget_high",
                            &mut self.thinking_budget_high,
                        ),
                        (
                            "agent_settings_thinking_budget_xhigh",
                            &mut self.thinking_budget_xhigh,
                        ),
                        (
                            "agent_settings_thinking_budget_max",
                            &mut self.thinking_budget_max,
                        ),
                    ] {
                        ui.label(language::text(language, label_key));
                        ui.add(egui::TextEdit::singleline(value).desired_width(120.0));
                        ui.end_row();
                    }
                });
            if let Some(error) = self.thinking_budgets_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_thinking_budgets",
                    )),
                )
                .clicked()
            {
                let budgets = (
                    parse_optional_budget(&self.thinking_budget_minimal),
                    parse_optional_budget(&self.thinking_budget_low),
                    parse_optional_budget(&self.thinking_budget_medium),
                    parse_optional_budget(&self.thinking_budget_high),
                    parse_optional_budget(&self.thinking_budget_xhigh),
                    parse_optional_budget(&self.thinking_budget_max),
                );
                match budgets {
                    (Ok(minimal), Ok(low), Ok(medium), Ok(high), Ok(xhigh), Ok(max)) => {
                        self.thinking_budgets_form_error = None;
                        self.save_thinking_budgets(app_agent::ai::ThinkingBudgets {
                            minimal,
                            low,
                            medium,
                            high,
                            xhigh,
                            max,
                        });
                    }
                    _ => {
                        self.thinking_budgets_form_error = Some(
                            language::text(language, "agent_settings_thinking_budgets_error")
                                .to_owned(),
                        );
                    }
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_queue_modes"));
            ui.label(language::text(
                language,
                "agent_settings_queue_modes_description",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_steering_mode"));
                egui::ComboBox::from_id_salt("agent_steering_mode")
                    .selected_text(queue_mode_label(language, self.steering_mode))
                    .show_ui(ui, |ui| {
                        for mode in queue_mode_options() {
                            ui.selectable_value(
                                &mut self.steering_mode,
                                Some(mode),
                                queue_mode_label(language, Some(mode)),
                            );
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_follow_up_mode"));
                egui::ComboBox::from_id_salt("agent_follow_up_mode")
                    .selected_text(queue_mode_label(language, self.follow_up_mode))
                    .show_ui(ui, |ui| {
                        for mode in queue_mode_options() {
                            ui.selectable_value(
                                &mut self.follow_up_mode,
                                Some(mode),
                                queue_mode_label(language, Some(mode)),
                            );
                        }
                    });
            });
            if ui
                .add_enabled(
                    self.action.is_none()
                        && self.steering_mode.is_some()
                        && self.follow_up_mode.is_some(),
                    egui::Button::new(language::text(language, "agent_settings_save_queue_modes")),
                )
                .clicked()
            {
                if let (Some(steering), Some(follow_up)) = (self.steering_mode, self.follow_up_mode)
                {
                    self.save_queue_modes(steering, follow_up);
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_double_escape_action",
            ));
            ui.label(language::text(
                language,
                "agent_settings_double_escape_action_description",
            ));
            ui.horizontal_wrapped(|ui| {
                let selected_action = if self.double_escape_action.is_empty() {
                    "tree"
                } else {
                    self.double_escape_action.as_str()
                };
                egui::ComboBox::from_id_salt("agent_double_escape_action")
                    .selected_text(double_escape_action_label(language, selected_action))
                    .show_ui(ui, |ui| {
                        for (action, key) in [
                            ("tree", "agent_settings_double_escape_tree"),
                            ("fork", "agent_settings_double_escape_fork"),
                            ("none", "agent_settings_double_escape_none"),
                        ] {
                            ui.selectable_value(
                                &mut self.double_escape_action,
                                action.to_owned(),
                                language::text(language, key),
                            );
                        }
                    });
                if ui
                    .add_enabled(
                        self.action.is_none()
                            && matches!(
                                self.double_escape_action.as_str(),
                                "tree" | "fork" | "none"
                            ),
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_save_double_escape_action",
                        )),
                    )
                    .clicked()
                {
                    self.save_double_escape_action(self.double_escape_action.clone());
                }
            });
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_retry"));
            ui.label(language::text(language, "agent_settings_retry_description"));
            ui.checkbox(
                &mut self.retry_enabled,
                language::text(language, "agent_settings_retry_enabled"),
            );
            egui::Grid::new("agent_retry_settings_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(language::text(language, "agent_settings_retry_max_retries"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.retry_max_retries)
                            .desired_width(100.0),
                    );
                    ui.end_row();
                    ui.label(language::text(language, "agent_settings_retry_base_delay"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.retry_base_delay_ms)
                            .desired_width(100.0),
                    );
                    ui.end_row();
                    ui.label(language::text(language, "agent_settings_retry_max_delay"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.retry_max_agent_delay_ms)
                            .desired_width(100.0),
                    );
                    ui.end_row();
                });
            if let Some(error) = self.retry_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(language, "agent_settings_save_retry")),
                )
                .clicked()
            {
                let max_retries = self.retry_max_retries.parse::<u32>();
                let base_delay_ms = self.retry_base_delay_ms.parse::<u64>();
                let max_agent_delay_ms = self.retry_max_agent_delay_ms.parse::<u64>();
                match (max_retries, base_delay_ms, max_agent_delay_ms) {
                    (Ok(max_retries), Ok(base_delay_ms), Ok(max_agent_delay_ms))
                        if max_retries <= 64 =>
                    {
                        self.retry_form_error = None;
                        self.save_retry_settings(
                            self.retry_enabled,
                            max_retries,
                            base_delay_ms,
                            max_agent_delay_ms,
                        );
                    }
                    _ => {
                        self.retry_form_error = Some(
                            language::text(language, "agent_settings_retry_values_error")
                                .to_owned(),
                        );
                    }
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_compaction"));
            ui.label(language::text(
                language,
                "agent_settings_compaction_description",
            ));
            ui.checkbox(
                &mut self.compaction_enabled,
                language::text(language, "agent_settings_compaction_enabled"),
            );
            egui::Grid::new("agent_compaction_settings_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(language::text(
                        language,
                        "agent_settings_compaction_reserve",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.compaction_reserve_tokens)
                            .desired_width(120.0),
                    );
                    ui.end_row();
                    ui.label(language::text(
                        language,
                        "agent_settings_compaction_keep_recent",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.compaction_keep_recent_tokens)
                            .desired_width(120.0),
                    );
                    ui.end_row();
                });
            if let Some(error) = self.compaction_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(language, "agent_settings_save_compaction")),
                )
                .clicked()
            {
                let reserve_tokens = self.compaction_reserve_tokens.parse::<i64>();
                let keep_recent_tokens = self.compaction_keep_recent_tokens.parse::<i64>();
                match (reserve_tokens, keep_recent_tokens) {
                    (Ok(reserve_tokens), Ok(keep_recent_tokens))
                        if reserve_tokens >= 0 && keep_recent_tokens >= 0 =>
                    {
                        self.compaction_form_error = None;
                        self.save_compaction_settings(
                            self.compaction_enabled,
                            reserve_tokens,
                            keep_recent_tokens,
                        );
                    }
                    _ => {
                        self.compaction_form_error = Some(
                            language::text(language, "agent_settings_compaction_values_error")
                                .to_owned(),
                        );
                    }
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_request_timeout"));
            ui.label(language::text(
                language,
                "agent_settings_request_timeout_description",
            ));
            ui.horizontal(|ui| {
                ui.label(language::text(
                    language,
                    "agent_settings_request_timeout_seconds",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.request_timeout_seconds)
                        .desired_width(120.0),
                );
            });
            if let Some(error) = self.request_timeout_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(Err(error)) = self.request_timeout_notice.as_ref() {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_request_timeout_save_error"),
                )
                .on_hover_text(error);
            } else if self
                .request_timeout_notice
                .as_ref()
                .is_some_and(Result::is_ok)
            {
                ui.label(language::text(
                    language,
                    "agent_settings_request_timeout_saved",
                ));
            }
            ui.add_space(8.0);
            if ui
                .button(language::text(
                    language,
                    "agent_settings_save_request_timeout",
                ))
                .clicked()
            {
                let timeout = if self.request_timeout_seconds.trim().is_empty() {
                    Some(None)
                } else {
                    self.request_timeout_seconds
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|seconds| *seconds > 0)
                        .map(Some)
                };
                if let Some(timeout) = timeout {
                    self.request_timeout_form_error = None;
                    let previous = preferences.clone();
                    let request_timeout_changed = previous.pi_request_timeout_seconds != timeout;
                    preferences.pi_request_timeout_seconds = timeout;
                    let save_result = preferences.save();
                    self.record_save_error("Save Agent request timeout preferences", &save_result);
                    self.request_timeout_notice = Some(match save_result {
                        Ok(()) => {
                            self.settings_changed |= request_timeout_changed;
                            Ok(())
                        }
                        Err(error) => {
                            *preferences = previous;
                            Err(error)
                        }
                    });
                } else {
                    self.request_timeout_notice = None;
                    self.request_timeout_form_error = Some(
                        language::text(language, "agent_settings_request_timeout_error").to_owned(),
                    );
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_stream_idle_timeout",
            ));
            ui.label(language::text(
                language,
                "agent_settings_stream_idle_timeout_description",
            ));
            ui.checkbox(
                &mut self.stream_idle_timeout_use_default,
                language::text(language, "agent_settings_stream_idle_timeout_default"),
            );
            ui.add_enabled_ui(!self.stream_idle_timeout_use_default, |ui| {
                ui.horizontal(|ui| {
                    ui.label(language::text(
                        language,
                        "agent_settings_stream_idle_timeout_seconds",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.stream_idle_timeout_seconds)
                            .desired_width(120.0),
                    );
                });
            });
            if let Some(error) = self.stream_idle_timeout_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_stream_idle_timeout",
                    )),
                )
                .clicked()
            {
                let timeout = if self.stream_idle_timeout_use_default {
                    Some(None)
                } else {
                    self.stream_idle_timeout_seconds
                        .parse::<u64>()
                        .ok()
                        .map(Some)
                };
                if let Some(timeout) = timeout {
                    self.stream_idle_timeout_form_error = None;
                    self.save_stream_idle_timeout(timeout);
                } else {
                    self.stream_idle_timeout_form_error = Some(
                        language::text(language, "agent_settings_stream_idle_timeout_error")
                            .to_owned(),
                    );
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_http_idle_timeout"));
            ui.label(language::text(
                language,
                "agent_settings_http_idle_timeout_description",
            ));
            ui.checkbox(
                &mut self.http_idle_timeout_use_default,
                language::text(language, "agent_settings_http_idle_timeout_default"),
            );
            ui.add_enabled_ui(!self.http_idle_timeout_use_default, |ui| {
                ui.horizontal(|ui| {
                    ui.label(language::text(
                        language,
                        "agent_settings_http_idle_timeout_milliseconds",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.http_idle_timeout_ms)
                            .desired_width(140.0),
                    );
                });
            });
            if let Some(error) = self.http_idle_timeout_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_http_idle_timeout",
                    )),
                )
                .clicked()
            {
                let timeout = if self.http_idle_timeout_use_default {
                    Some(None)
                } else {
                    self.http_idle_timeout_ms
                        .trim()
                        .parse::<i64>()
                        .ok()
                        .filter(|value| *value >= 0)
                        .map(Some)
                };
                if let Some(timeout) = timeout {
                    self.http_idle_timeout_form_error = None;
                    self.save_http_idle_timeout(timeout);
                } else {
                    self.http_idle_timeout_form_error = Some(
                        language::text(language, "agent_settings_http_idle_timeout_error")
                            .to_owned(),
                    );
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_http_proxy"));
            ui.label(language::text(
                language,
                "agent_settings_http_proxy_description",
            ));
            ui.horizontal_wrapped(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.http_proxy)
                        .id(egui::Id::new(HTTP_PROXY_FIELD_ID))
                        .desired_width(310.0)
                        .password(!self.http_proxy_visible)
                        .hint_text("http://127.0.0.1:7890"),
                );
                if response.changed() {
                    self.http_proxy_form_error = None;
                }
                if ui
                    .checkbox(
                        &mut self.http_proxy_visible,
                        language::text(language, "agent_settings_http_proxy_show"),
                    )
                    .changed()
                {
                    ui.ctx().data_mut(|data| {
                        data.remove::<egui::text_edit::TextEditState>(egui::Id::new(
                            HTTP_PROXY_FIELD_ID,
                        ))
                    });
                }
            });
            if ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"]
                .iter()
                .any(|key| std::env::var_os(key).is_some())
            {
                ui.small(language::text(
                    language,
                    "agent_settings_http_proxy_environment_override",
                ));
            }
            if let Some(error) = self.http_proxy_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(language, "agent_settings_save_http_proxy")),
                )
                .clicked()
            {
                let value = nonempty_string(&self.http_proxy);
                if value
                    .as_deref()
                    .is_some_and(|value| !valid_http_proxy_url(value))
                {
                    self.http_proxy_form_error = Some(
                        language::text(language, "agent_settings_http_proxy_error").to_owned(),
                    );
                } else {
                    self.http_proxy_form_error = None;
                    self.save_http_proxy(value);
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_shell_command_prefix",
            ));
            ui.label(language::text(
                language,
                "agent_settings_shell_command_prefix_description",
            ));
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_settings_shell_command_prefix_impact"),
            );
            if ui
                .add(
                    egui::TextEdit::multiline(&mut self.shell_command_prefix)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                self.shell_command_prefix_form_error = None;
            }
            if let Some(error) = self.shell_command_prefix_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_shell_command_prefix",
                    )),
                )
                .clicked()
            {
                let prefix = (!self.shell_command_prefix.trim().is_empty())
                    .then(|| self.shell_command_prefix.clone());
                if prefix
                    .as_deref()
                    .is_some_and(|prefix| !valid_shell_command_prefix(prefix))
                {
                    self.shell_command_prefix_form_error = Some(
                        language::text(language, "agent_settings_shell_command_prefix_error")
                            .to_owned(),
                    );
                } else {
                    self.shell_command_prefix_form_error = None;
                    self.save_shell_command_prefix(prefix);
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_default_tools"));
            ui.label(language::text(
                language,
                "agent_settings_default_tools_description",
            ));
            ui.checkbox(
                &mut self.default_tools_follow_upstream_default,
                language::text(language, "agent_settings_default_tools_follow_default"),
            );
            ui.add_enabled_ui(!self.default_tools_follow_upstream_default, |ui| {
                egui::Grid::new("agent-settings-default-tools")
                    .num_columns(3)
                    .show(ui, |ui| {
                        for (index, name) in app_agent::builtin_chat_tool_names().iter().enumerate()
                        {
                            let mut selected = self.default_tools_selected.contains(*name);
                            if ui.checkbox(&mut selected, *name).changed() {
                                if selected {
                                    self.default_tools_selected.insert((*name).to_owned());
                                } else {
                                    self.default_tools_selected.remove(*name);
                                }
                            }
                            if index % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
            });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_save_default_tools",
                    )),
                )
                .clicked()
            {
                let tools = if self.default_tools_follow_upstream_default {
                    None
                } else {
                    let mut tools = self.default_tools_unmodeled.clone();
                    tools.extend(
                        app_agent::builtin_chat_tool_names()
                            .iter()
                            .filter(|tool| self.default_tools_selected.contains(**tool))
                            .map(|tool| (*tool).to_owned()),
                    );
                    Some(tools)
                };
                self.save_default_tools(tools);
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_extension_cdn_default",
            ));
            ui.label(language::text(
                language,
                "agent_settings_extension_cdn_default_description",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(
                    language,
                    "agent_settings_extension_cdn_default_field",
                ));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.cdn_base_url)
                        .desired_width(310.0)
                        .hint_text("https://cdn.example.com"),
                );
                if response.changed() {
                    self.cdn_base_url_form_error = None;
                }
            });
            if let Some(error) = self.cdn_base_url_form_error.as_ref() {
                ui.colored_label(app_material::warning(), error);
            }
            if ui
                .add_enabled(
                    self.action.is_none(),
                    egui::Button::new(language::text(
                        language,
                        "agent_settings_extension_cdn_default_save",
                    )),
                )
                .clicked()
            {
                let value = nonempty_string(&self.cdn_base_url);
                let valid = value
                    .as_deref()
                    .map(app_agent::validate_prebuilt_extension_cdn_base_url)
                    .transpose();
                match valid {
                    Ok(_) => {
                        self.cdn_base_url_form_error = None;
                        self.save_cdn_base_url(value);
                    }
                    Err(_) => {
                        self.cdn_base_url_form_error = Some(
                            language::text(language, "agent_settings_extension_cdn_invalid")
                                .to_owned(),
                        );
                    }
                }
            }
        });

        self.show_resource_directories(ui, theme, language);

        self.show_configured_providers(ui, theme, language);
        self.show_native_extensions(ui, theme, language);

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_credentials"));
            ui.label(language::text(
                language,
                "agent_settings_credentials_description",
            ));
            let providers = provider_choices(models, &self.providers_with_credentials);
            if !providers.is_empty() {
                if let Some(target) = self.pending_credential_provider_target.take() {
                    if let Some(provider) = providers
                        .iter()
                        .find(|provider| provider.eq_ignore_ascii_case(&target))
                    {
                        if self.selected_provider != *provider {
                            self.clear_secret(ui.ctx());
                            self.provider_probe_notice = None;
                        }
                        self.selected_provider = provider.clone();
                        self.credential_provider_target_unavailable = false;
                    } else {
                        self.credential_provider_target_unavailable = true;
                    }
                }
            }
            if self.loaded
                && self.loading.is_none()
                && self.action.is_none()
                && self.provider_probe.is_none()
            {
                if let Some(target) = self.pending_credential_removal_target.take() {
                    if let Some(provider) = providers
                        .iter()
                        .find(|provider| provider.eq_ignore_ascii_case(&target))
                        .filter(|provider| {
                            self.providers_with_credentials
                                .iter()
                                .any(|saved| saved.eq_ignore_ascii_case(provider))
                        })
                    {
                        if self.selected_provider != *provider {
                            self.clear_secret(ui.ctx());
                            self.provider_probe_notice = None;
                        }
                        self.selected_provider = provider.clone();
                        self.credential_removal_target_unavailable = false;
                        self.remove_credential(provider.clone());
                    } else {
                        self.credential_removal_target_unavailable = true;
                    }
                }
            }
            if self.credential_provider_target_unavailable {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_credential_provider_unavailable"),
                );
            }
            if self.credential_removal_target_unavailable {
                ui.colored_label(
                    app_material::warning(),
                    language::text(
                        language,
                        "agent_settings_credential_remove_provider_unavailable",
                    ),
                );
            }
            if providers.is_empty() {
                ui.label(language::text(language, "agent_settings_no_providers"));
                return;
            }
            if !providers
                .iter()
                .any(|provider| provider == &self.selected_provider)
            {
                self.selected_provider = providers[0].clone();
            }
            let previous_provider = self.selected_provider.clone();
            egui::ComboBox::from_id_salt("agent_credential_provider")
                .selected_text(&self.selected_provider)
                .show_ui(ui, |ui| {
                    for provider in &providers {
                        ui.selectable_value(
                            &mut self.selected_provider,
                            provider.clone(),
                            provider,
                        );
                    }
                });
            if previous_provider != self.selected_provider {
                self.credential_provider_target_unavailable = false;
                self.credential_removal_target_unavailable = false;
                self.clear_secret(ui.ctx());
                self.provider_probe_notice = None;
            }
            let has_credential = self
                .providers_with_credentials
                .contains(&self.selected_provider);
            let probe_target = self.provider_probe_target(models);
            ui.label(format!(
                "{}: {}",
                language::text(language, "agent_settings_credential_status"),
                language::text(
                    language,
                    if has_credential {
                        "agent_settings_configured"
                    } else {
                        "agent_settings_not_configured"
                    }
                )
            ));
            ui.add(
                egui::TextEdit::singleline(&mut self.api_key)
                    .id(egui::Id::new(API_KEY_FIELD_ID))
                    .password(true)
                    .desired_width(320.0)
                    .hint_text(language::text(language, "agent_settings_api_key_hint")),
            );
            if let Some((_, base_url)) = probe_target.as_ref() {
                ui.small(
                    language::text(language, "agent_settings_probe_target")
                        .replace("{url}", base_url),
                );
                if base_url.starts_with("http://") {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_settings_probe_http_warning"),
                    );
                }
            } else {
                ui.small(language::text(language, "agent_settings_probe_unavailable"));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.api_key.trim().is_empty()
                            && self.action.is_none()
                            && self.provider_probe.is_none(),
                        egui::Button::new(language::text(language, "agent_settings_save_key")),
                    )
                    .clicked()
                {
                    let secret = std::mem::take(&mut self.api_key);
                    self.clear_secret(ui.ctx());
                    self.save_credential(self.selected_provider.clone(), secret);
                }
                if ui
                    .add_enabled(
                        has_credential && self.action.is_none() && self.provider_probe.is_none(),
                        egui::Button::new(language::text(language, "agent_settings_remove_key")),
                    )
                    .clicked()
                {
                    self.remove_credential(self.selected_provider.clone());
                }
                if ui
                    .add_enabled(
                        !self.api_key.trim().is_empty()
                            && probe_target.is_some()
                            && self.action.is_none()
                            && self.provider_probe.is_none(),
                        egui::Button::new(language::text(language, "agent_settings_probe_button")),
                    )
                    .clicked()
                {
                    if let Some((api, base_url)) = probe_target.clone() {
                        self.start_provider_probe(
                            self.selected_provider.clone(),
                            api,
                            base_url,
                            Zeroizing::new(self.api_key.clone()),
                        );
                    }
                }
            });
        });

        if self.action.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_settings_saving"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.provider_probe.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_settings_probe_running"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some((provider, result)) = self.provider_probe_notice.as_ref() {
            ui.add_space(8.0);
            match result {
                Ok(result) => {
                    ui.label(
                        language::text(language, "agent_settings_probe_success")
                            .replace("{provider}", provider)
                            .replace("{status}", &result.status.to_string())
                            .replace("{latency}", &result.latency_ms.to_string()),
                    );
                    if let Some(count) = result.model_count {
                        ui.small(
                            language::text(language, "agent_settings_probe_models")
                                .replace("{count}", &count.to_string()),
                        );
                    } else {
                        ui.small(language::text(
                            language,
                            "agent_settings_probe_models_unknown",
                        ));
                    }
                }
                Err(_) => {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_settings_probe_failed")
                            .replace("{provider}", provider),
                    );
                }
            }
        }
        if let Some(notice) = self.notice.as_ref() {
            ui.add_space(8.0);
            match notice {
                Ok(action) => {
                    ui.label(language::text(
                        language,
                        match action {
                            Action::SaveDefault => "agent_settings_default_saved",
                            Action::SaveDefaultThinkingLevel => {
                                "agent_settings_default_thinking_level_saved"
                            }
                            Action::SaveThinkingBudgets => "agent_settings_thinking_budgets_saved",
                            Action::SaveHttpIdleTimeout => "agent_settings_http_idle_timeout_saved",
                            Action::SaveHttpProxy => "agent_settings_http_proxy_saved",
                            Action::SaveShellCommandPrefix => {
                                "agent_settings_shell_command_prefix_saved"
                            }
                            Action::SaveDefaultTools => "agent_settings_default_tools_saved",
                            Action::SaveCdnBaseUrl => "agent_settings_extension_cdn_saved",
                            Action::SaveRetrySettings => "agent_settings_retry_saved",
                            Action::SaveCompactionSettings => "agent_settings_compaction_saved",
                            Action::SaveStreamIdleTimeout => {
                                "agent_settings_stream_idle_timeout_saved"
                            }
                            Action::SaveQueueModes => "agent_settings_queue_modes_saved",
                            Action::SaveDoubleEscapeAction => {
                                "agent_settings_double_escape_action_saved"
                            }
                            Action::SaveResourceDirs => "agent_settings_resource_dirs_saved",
                            Action::SaveCredential => "agent_settings_key_saved",
                            Action::RemoveCredential => "agent_settings_key_removed",
                            Action::SaveProvider => "agent_settings_provider_saved",
                            Action::RemoveProvider => "agent_settings_provider_removed",
                            Action::InstallExtensionPackage => {
                                "agent_settings_extension_package_installed"
                            }
                            Action::UpdateExtensionPackage => {
                                "agent_settings_extension_package_updated"
                            }
                            Action::UninstallExtensionPackage => {
                                "agent_settings_extension_package_uninstalled"
                            }
                            Action::ApproveExtension => "agent_settings_extension_enabled",
                            Action::RevokeExtension => "agent_settings_extension_disabled",
                        },
                    ));
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_settings_error"),
                    );
                    ui.small(error);
                }
            };
        }
    }

    fn show_resource_directories(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
    ) {
        let actions_enabled = self.action.is_none();
        let mut choose_skill_dir = false;
        let mut choose_prompt_dir = false;
        let mut choose_prompt_file = false;
        let mut remove_skill_dir = None;
        let mut remove_prompt_dir = None;
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_resource_dirs"));
            ui.label(language::text(
                language,
                "agent_settings_resource_dirs_description",
            ));
            ui.small(language::text(
                language,
                "agent_settings_resource_dirs_notice",
            ));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(language, "agent_settings_add_skill_dir")),
                    )
                    .clicked()
                {
                    choose_skill_dir = true;
                }
                if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_add_prompt_dir",
                        )),
                    )
                    .clicked()
                {
                    choose_prompt_dir = true;
                }
                if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_add_prompt_file",
                        )),
                    )
                    .clicked()
                {
                    choose_prompt_file = true;
                }
            });
            if self.skill_dirs.is_empty() {
                ui.weak(language::text(language, "agent_settings_skill_dirs_empty"));
            } else {
                ui.collapsing(
                    language::text(language, "agent_settings_skill_dirs"),
                    |ui| {
                        for (index, path) in self.skill_dirs.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.small(path);
                                if ui
                                    .add_enabled(
                                        actions_enabled,
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_settings_remove_resource_dir",
                                        )),
                                    )
                                    .clicked()
                                {
                                    remove_skill_dir = Some(index);
                                }
                            });
                        }
                    },
                );
            }
            if self.prompt_dirs.is_empty() {
                ui.weak(language::text(language, "agent_settings_prompt_dirs_empty"));
            } else {
                ui.collapsing(
                    language::text(language, "agent_settings_prompt_dirs"),
                    |ui| {
                        for (index, path) in self.prompt_dirs.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.small(path);
                                if ui
                                    .add_enabled(
                                        actions_enabled,
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_settings_remove_resource_dir",
                                        )),
                                    )
                                    .clicked()
                                {
                                    remove_prompt_dir = Some(index);
                                }
                            });
                        }
                    },
                );
            }
            ui.add_enabled_ui(actions_enabled, |ui| {
                if ui
                    .add_enabled(
                        self.resource_dirs_dirty,
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_save_resource_dirs",
                        )),
                    )
                    .clicked()
                {
                    self.save_resource_dirs();
                }
            });
        });
        if let Some(index) = remove_skill_dir {
            self.skill_dirs.remove(index);
            self.resource_dirs_dirty = true;
        }
        if let Some(index) = remove_prompt_dir {
            self.prompt_dirs.remove(index);
            self.resource_dirs_dirty = true;
        }
        if choose_skill_dir {
            self.choose_resource_path(ResourcePathKind::Skill, language);
        } else if choose_prompt_dir {
            self.choose_resource_path(ResourcePathKind::PromptDirectory, language);
        } else if choose_prompt_file {
            self.choose_resource_path(ResourcePathKind::PromptFile, language);
        }
    }

    fn choose_resource_path(&mut self, kind: ResourcePathKind, language: Language) {
        let dialog = rfd::FileDialog::new();
        let selected = match kind {
            ResourcePathKind::Skill | ResourcePathKind::PromptDirectory => dialog.pick_folder(),
            ResourcePathKind::PromptFile => dialog.add_filter("Markdown", &["md"]).pick_file(),
        };
        let Some(path) = selected else {
            return;
        };
        let Ok(path) = std::fs::canonicalize(path) else {
            self.notice = Some(Err(language::text(
                language,
                "agent_settings_resource_dir_error",
            )
            .to_owned()));
            return;
        };
        let valid_path = match kind {
            ResourcePathKind::Skill | ResourcePathKind::PromptDirectory => path.is_dir(),
            ResourcePathKind::PromptFile => {
                path.is_file()
                    && path.extension().is_some_and(|extension| {
                        extension.to_string_lossy().eq_ignore_ascii_case("md")
                    })
            }
        };
        if !valid_path {
            self.notice = Some(Err(language::text(
                language,
                "agent_settings_resource_dir_error",
            )
            .to_owned()));
            return;
        }
        let Some(path) = path.to_str().map(str::to_owned) else {
            self.notice = Some(Err(language::text(
                language,
                "agent_settings_resource_dir_error",
            )
            .to_owned()));
            return;
        };
        let directories = match kind {
            ResourcePathKind::Skill => &mut self.skill_dirs,
            ResourcePathKind::PromptDirectory | ResourcePathKind::PromptFile => {
                &mut self.prompt_dirs
            }
        };
        if !directories.contains(&path) {
            directories.push(path);
            self.resource_dirs_dirty = true;
            self.notice = None;
        }
    }

    fn show_configured_providers(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
    ) {
        let actions_enabled = self.action.is_none() && self.provider_probe.is_none();
        let mut selected_provider = self.selected_configured_provider.clone();
        let mut add_provider = false;
        let mut remove_provider = false;
        let mut confirm_remove_provider = false;
        let mut cancel_remove_provider = false;
        let mut save_provider = false;
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_custom_providers"));
            ui.label(language::text(
                language,
                "agent_settings_custom_provider_description",
            ));
            ui.small(language::text(
                language,
                "agent_settings_custom_provider_notice",
            ));
            ui.horizontal_wrapped(|ui| {
                let selected_label = selected_provider
                    .as_ref()
                    .and_then(|id| {
                        self.configured_providers
                            .iter()
                            .find(|provider| &provider.id == id)
                    })
                    .map(|provider| {
                        if provider.name.is_empty() {
                            provider.id.clone()
                        } else {
                            format!("{} · {}", provider.name, provider.id)
                        }
                    })
                    .unwrap_or_else(|| {
                        language::text(language, "agent_settings_new_provider").to_owned()
                    });
                egui::ComboBox::from_id_salt("agent_custom_provider_select")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for provider in &self.configured_providers {
                            let label = if provider.name.is_empty() {
                                provider.id.clone()
                            } else {
                                format!("{} · {}", provider.name, provider.id)
                            };
                            ui.selectable_value(
                                &mut selected_provider,
                                Some(provider.id.clone()),
                                label,
                            );
                        }
                    });
                if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(language, "agent_settings_add_provider")),
                    )
                    .clicked()
                {
                    add_provider = true;
                }
            });

            if selected_provider != self.selected_configured_provider {
                // The selected form is refreshed after this card is drawn.
            }
            let editing = selected_provider.is_some();
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_provider_id"));
                ui.add_enabled(
                    !editing && actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.id)
                        .hint_text(language::text(language, "agent_settings_provider_id_hint")),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_provider_name"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.name)
                        .hint_text(language::text(language, "agent_settings_optional")),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_protocol"));
                egui::ComboBox::from_id_salt("agent_custom_provider_protocol")
                    .selected_text(&self.provider_form.api)
                    .show_ui(ui, |ui| {
                        for protocol in [
                            "anthropic-messages",
                            "openai-completions",
                            "openai-responses",
                        ] {
                            ui.selectable_value(
                                &mut self.provider_form.api,
                                protocol.to_owned(),
                                protocol,
                            );
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_provider_base_url"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.base_url)
                        .desired_width(320.0)
                        .hint_text("https://api.example.com/v1"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_model_id"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.model_id),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_model_name"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.model_name)
                        .hint_text(language::text(language, "agent_settings_optional")),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_model_base_url"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_form.model_base_url)
                        .desired_width(320.0)
                        .hint_text(language::text(language, "agent_settings_optional")),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language, "agent_settings_context_window"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_context_window)
                        .hint_text(language::text(language, "agent_settings_optional")),
                );
                ui.label(language::text(language, "agent_settings_max_tokens"));
                ui.add_enabled(
                    actions_enabled,
                    egui::TextEdit::singleline(&mut self.provider_max_tokens)
                        .hint_text(language::text(language, "agent_settings_optional")),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.provider_form.reasoning,
                    language::text(language, "agent_settings_supports_reasoning"),
                );
                ui.checkbox(
                    &mut self.provider_form.supports_images,
                    language::text(language, "agent_settings_supports_images"),
                );
                ui.checkbox(
                    &mut self.provider_form.auth_header,
                    language::text(language, "agent_settings_bearer_auth"),
                );
            });
            if self.provider_form.has_inline_api_key {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_inline_key_notice"),
                );
            }
            if let Some(error) = &self.provider_form_error {
                ui.colored_label(app_material::warning(), error);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(language, "agent_settings_save_provider")),
                    )
                    .clicked()
                {
                    save_provider = true;
                }
                if editing {
                    if self.pending_provider_removal.as_deref() == selected_provider.as_deref() {
                        ui.label(language::text(
                            language,
                            "agent_settings_confirm_provider_removal",
                        ));
                        if ui
                            .add_enabled(
                                actions_enabled,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_settings_confirm_remove_provider",
                                )),
                            )
                            .clicked()
                        {
                            confirm_remove_provider = true;
                        }
                        if ui
                            .add_enabled(
                                actions_enabled,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_settings_cancel_provider_removal",
                                )),
                            )
                            .clicked()
                        {
                            cancel_remove_provider = true;
                        }
                    } else if ui
                        .add_enabled(
                            actions_enabled,
                            egui::Button::new(language::text(
                                language,
                                "agent_settings_remove_provider",
                            )),
                        )
                        .clicked()
                    {
                        remove_provider = true;
                    }
                }
            });
        });

        if add_provider {
            self.select_configured_provider(None);
            self.provider_form = app_agent::ConfiguredProvider::new_draft();
        } else if selected_provider != self.selected_configured_provider {
            self.select_configured_provider(selected_provider);
        } else if save_provider {
            self.save_configured_provider(language);
        } else if remove_provider {
            self.pending_provider_removal = self.selected_configured_provider.clone();
        } else if cancel_remove_provider {
            self.pending_provider_removal = None;
        } else if confirm_remove_provider {
            if let Some(provider_id) = self.selected_configured_provider.clone() {
                self.run_action(Action::RemoveProvider, move || {
                    app_agent::remove_configured_provider(&provider_id)
                });
            }
        }
    }

    fn show_native_extension_packages(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
    ) {
        let actions_enabled = self.action.is_none();
        let package_check_running = self.package_update_check.is_some();
        let mut review_install = false;
        let mut confirm_pending = false;
        let mut cancel_pending = false;
        let mut update_check = None;
        let mut pending_action = None;
        let mut choose_local_path = false;
        let mut clear_local_path = false;
        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(
                language,
                "agent_settings_extension_packages_title",
            ));
            ui.label(language::text(
                language,
                "agent_settings_extension_packages_description",
            ));
            if self.native_packages_error {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_extension_packages_unavailable"),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text(
                        language,
                        "agent_settings_extension_package_name",
                    ));
                    ui.add(egui::TextEdit::singleline(&mut self.package_name).desired_width(150.0));
                    ui.label(language::text(
                        language,
                        "agent_settings_extension_package_version",
                    ));
                    ui.add_enabled(
                        self.package_local_path.is_none(),
                        egui::TextEdit::singleline(&mut self.package_version).desired_width(105.0),
                    );
                    ui.label(language::text(
                        language,
                        "agent_settings_extension_package_repository",
                    ));
                    ui.add_enabled_ui(!self.package_build_from_source, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.package_repository)
                                .desired_width(190.0),
                        );
                    });
                });
                let source_build_changed = ui
                    .checkbox(
                        &mut self.package_build_from_source,
                        language::text(
                            language,
                            "agent_settings_extension_package_build_from_source",
                        ),
                    )
                    .changed();
                if source_build_changed && self.package_build_from_source {
                    self.package_repository.clear();
                    self.package_cdn_base_url.clear();
                    self.package_cdn_base_url_form_error = None;
                } else if source_build_changed {
                    self.package_local_path = None;
                }
                if self.package_build_from_source {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(language::text(
                                language,
                                "agent_settings_extension_package_choose_local",
                            ))
                            .clicked()
                        {
                            choose_local_path = true;
                        }
                        if let Some(path) = self.package_local_path.as_ref() {
                            ui.small(path.display().to_string());
                            if ui
                                .button(language::text(
                                    language,
                                    "agent_settings_extension_package_clear_local",
                                ))
                                .clicked()
                            {
                                clear_local_path = true;
                            }
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(language::text(
                            language,
                            "agent_settings_extension_package_cdn",
                        ));
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.package_cdn_base_url)
                                .desired_width(310.0)
                                .hint_text("https://cdn.example.com"),
                        );
                        if response.changed() {
                            self.package_cdn_base_url_form_error = None;
                        }
                    });
                }
                ui.small(language::text(
                    language,
                    if self.package_local_path.is_some() {
                        "agent_settings_extension_package_local_note"
                    } else if self.package_build_from_source {
                        "agent_settings_extension_package_build_note"
                    } else {
                        "agent_settings_extension_package_cdn_note"
                    },
                ));
                if let Some(error) = self.package_cdn_base_url_form_error.as_ref() {
                    ui.colored_label(app_material::warning(), error);
                }
                if ui
                    .add_enabled(
                        actions_enabled
                            && !package_check_running
                            && self.pending_package_action.is_none()
                            && (self.package_local_path.is_some()
                                || !self.package_name.trim().is_empty()),
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_extension_package_review_install",
                        )),
                    )
                    .clicked()
                {
                    review_install = true;
                }
                if self.native_packages.is_empty() {
                    ui.label(language::text(
                        language,
                        "agent_settings_extension_packages_empty",
                    ));
                } else {
                    for package in &self.native_packages {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{} · {}", package.name, package.version));
                            ui.small(language::text(
                                language,
                                if package.prebuilt {
                                    "agent_settings_extension_package_prebuilt"
                                } else {
                                    "agent_settings_extension_package_local"
                                },
                            ));
                        });
                        let update = self.package_update_results.get(&package.name);
                        if let Some(Err(error)) = update {
                            ui.colored_label(app_material::warning(), error);
                        } else if let Some(Ok(Some(version))) = update {
                            if !app_agent::cli::updates::is_newer(&package.version, version) {
                                ui.small(language::text(
                                    language,
                                    "agent_settings_extension_package_up_to_date",
                                ));
                            } else {
                                ui.small(
                                    language::text(
                                        language,
                                        "agent_settings_extension_package_update_available",
                                    )
                                    .replace("{version}", version),
                                );
                                if ui
                                    .add_enabled(
                                        actions_enabled
                                            && !package_check_running
                                            && self.pending_package_action.is_none(),
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_settings_extension_package_review_update",
                                        )),
                                    )
                                    .clicked()
                                {
                                    let cdn_base_url = (!self.package_build_from_source
                                        && self.package_local_path.is_none())
                                    .then(|| nonempty_string(&self.package_cdn_base_url))
                                    .flatten();
                                    pending_action = Some(PendingExtensionPackageAction::Update {
                                        name: package.name.clone(),
                                        version: version.clone(),
                                        cdn_base_url,
                                    });
                                }
                            }
                        } else if matches!(update, Some(Ok(None))) {
                            ui.small(language::text(
                                language,
                                "agent_settings_extension_package_update_unavailable",
                            ));
                        }
                        ui.horizontal(|ui| {
                            if package.prebuilt
                                && ui
                                    .add_enabled(
                                        actions_enabled
                                            && !package_check_running
                                            && self.pending_package_action.is_none(),
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_settings_extension_package_check_update",
                                        )),
                                    )
                                    .clicked()
                            {
                                update_check = Some(package.name.clone());
                            }
                            if ui
                                .add_enabled(
                                    actions_enabled
                                        && !package_check_running
                                        && self.pending_package_action.is_none(),
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_settings_extension_package_review_uninstall",
                                    )),
                                )
                                .clicked()
                            {
                                pending_action = Some(PendingExtensionPackageAction::Uninstall {
                                    name: package.name.clone(),
                                });
                            }
                        });
                    }
                }
            }
            if let Some(action) = self.pending_package_action.as_ref() {
                ui.separator();
                ui.colored_label(
                    app_material::warning(),
                    language::text(
                        language,
                        match action {
                            PendingExtensionPackageAction::Install {
                                local_path: Some(_),
                                ..
                            } => "agent_settings_extension_package_local_warning",
                            PendingExtensionPackageAction::Install {
                                build_from_source: true,
                                ..
                            } => "agent_settings_extension_package_build_warning",
                            _ => "agent_settings_extension_package_action_warning",
                        },
                    ),
                );
                ui.label(package_action_summary(action, language));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            actions_enabled && !package_check_running,
                            egui::Button::new(language::text(
                                language,
                                "agent_settings_extension_package_confirm",
                            )),
                        )
                        .clicked()
                    {
                        confirm_pending = true;
                    }
                    if ui
                        .add_enabled(
                            actions_enabled,
                            egui::Button::new(language::text(
                                language,
                                "agent_settings_extension_package_cancel",
                            )),
                        )
                        .clicked()
                    {
                        cancel_pending = true;
                    }
                });
            }
            if package_check_running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(language::text(
                        language,
                        "agent_settings_extension_package_checking",
                    ));
                });
            }
        });
        if choose_local_path {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                match app_agent::canonicalize_native_extension_source_path(&path) {
                    Ok(path) => {
                        self.package_local_path = Some(path);
                        self.package_build_from_source = true;
                        self.package_version.clear();
                        self.package_repository.clear();
                        self.package_cdn_base_url.clear();
                        self.package_cdn_base_url_form_error = None;
                    }
                    Err(error) => self.notice = Some(Err(error)),
                }
            }
        }
        if clear_local_path {
            self.package_local_path = None;
        }
        if review_install {
            let name = self.package_name.trim().to_owned();
            let version = nonempty_string(&self.package_version);
            let build_from_source = self.package_build_from_source;
            let repository = (!build_from_source)
                .then(|| nonempty_string(&self.package_repository))
                .flatten();
            let cdn_base_url = (!build_from_source && self.package_local_path.is_none())
                .then(|| nonempty_string(&self.package_cdn_base_url))
                .flatten();
            if cdn_base_url
                .as_deref()
                .map(app_agent::validate_prebuilt_extension_cdn_base_url)
                .transpose()
                .is_ok()
            {
                self.package_cdn_base_url_form_error = None;
                self.pending_package_action = Some(PendingExtensionPackageAction::Install {
                    name,
                    version,
                    repository,
                    cdn_base_url,
                    build_from_source,
                    local_path: self.package_local_path.clone(),
                });
            } else {
                self.package_cdn_base_url_form_error = Some(
                    language::text(language, "agent_settings_extension_cdn_invalid").to_owned(),
                );
            }
        }
        if let Some(action) = pending_action {
            let valid_cdn = match &action {
                PendingExtensionPackageAction::Update { cdn_base_url, .. } => cdn_base_url
                    .as_deref()
                    .map(app_agent::validate_prebuilt_extension_cdn_base_url)
                    .transpose()
                    .is_ok(),
                _ => true,
            };
            if valid_cdn {
                self.package_cdn_base_url_form_error = None;
                self.pending_package_action = Some(action);
            } else {
                self.package_cdn_base_url_form_error = Some(
                    language::text(language, "agent_settings_extension_cdn_invalid").to_owned(),
                );
            }
        }
        if cancel_pending {
            self.pending_package_action = None;
        }
        if confirm_pending {
            if let Some(action) = self.pending_package_action.take() {
                match action {
                    PendingExtensionPackageAction::Install {
                        name,
                        version,
                        repository,
                        cdn_base_url,
                        build_from_source,
                        local_path,
                    } => self.run_action(Action::InstallExtensionPackage, move || {
                        if let Some(path) = local_path {
                            app_agent::install_native_extension_from_path(
                                &path,
                                nonempty_string(&name).as_deref(),
                            )
                        } else if build_from_source {
                            app_agent::install_native_extension_from_source(
                                &name,
                                version.as_deref(),
                            )
                        } else {
                            app_agent::install_prebuilt_native_extension(
                                &name,
                                version.as_deref(),
                                repository.as_deref(),
                                cdn_base_url.as_deref(),
                            )
                        }
                    }),
                    PendingExtensionPackageAction::Update {
                        name,
                        version,
                        cdn_base_url,
                    } => self.run_action(Action::UpdateExtensionPackage, move || {
                        app_agent::install_prebuilt_native_extension(
                            &name,
                            Some(&version),
                            None,
                            cdn_base_url.as_deref(),
                        )
                    }),
                    PendingExtensionPackageAction::Uninstall { name } => self
                        .run_action(Action::UninstallExtensionPackage, move || {
                            app_agent::uninstall_native_extension_package(&name)
                        }),
                }
            }
        }
        if let Some(name) = update_check {
            self.check_native_extension_package_update(name);
        }
    }

    fn show_native_extensions(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        self.show_native_extension_packages(ui, theme, language);
        self.resource_management.show(ui, theme, language);
        let actions_enabled = self.action.is_none();
        let mut review = None;
        let mut approve = None;
        let mut revoke = None;
        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_extensions_title"));
            ui.label(language::text(
                language,
                "agent_settings_extensions_description",
            ));
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_settings_extensions_warning"),
            );
            ui.small(language::text(
                language,
                "agent_settings_extensions_activation",
            ));
            if self.native_extensions_error {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_extensions_unavailable"),
                );
                return;
            }
            if self.native_extensions.is_empty() {
                ui.label(language::text(language, "agent_settings_extensions_empty"));
                return;
            }
            for extension in &self.native_extensions {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{} · {}", extension.name, extension.version));
                    ui.label(language::text(
                        language,
                        if extension.approved {
                            "agent_settings_extension_approved"
                        } else {
                            "agent_settings_extension_not_approved"
                        },
                    ));
                });
                ui.small(extension.path.display().to_string());
                ui.small(format!("SHA-256: {}", extension.sha256));
                let is_pending = self
                    .pending_native_extension
                    .as_ref()
                    .is_some_and(|pending| {
                        pending.path == extension.path && pending.sha256 == extension.sha256
                    });
                if is_pending && !extension.approved {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_settings_extension_review_warning"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                actions_enabled,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_settings_extension_confirm_enable",
                                )),
                            )
                            .clicked()
                        {
                            approve = Some(extension.clone());
                        }
                        if ui
                            .add_enabled(
                                actions_enabled,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_settings_extension_cancel",
                                )),
                            )
                            .clicked()
                        {
                            review = Some(None);
                        }
                    });
                } else if extension.approved {
                    if ui
                        .add_enabled(
                            actions_enabled,
                            egui::Button::new(language::text(
                                language,
                                "agent_settings_extension_disable",
                            )),
                        )
                        .clicked()
                    {
                        revoke = Some(extension.clone());
                    }
                } else if ui
                    .add_enabled(
                        actions_enabled,
                        egui::Button::new(language::text(
                            language,
                            "agent_settings_extension_review_enable",
                        )),
                    )
                    .clicked()
                {
                    review = Some(Some(extension.clone()));
                }
            }
        });
        if let Some(extension) = review {
            self.pending_native_extension = extension;
        }
        if let Some(extension) = approve {
            self.pending_native_extension = None;
            let path = extension.path;
            let sha256 = extension.sha256;
            self.run_action(Action::ApproveExtension, move || {
                app_agent::set_native_extension_approval(&path, &sha256, true)
            });
        } else if let Some(extension) = revoke {
            self.pending_native_extension = None;
            let path = extension.path;
            let sha256 = extension.sha256;
            self.run_action(Action::RevokeExtension, move || {
                app_agent::set_native_extension_approval(&path, &sha256, false)
            });
        }
    }

    fn apply_pending_provider_removal_target(&mut self, language: Language) {
        if !self.loaded {
            return;
        }
        let Some(target) = self.pending_provider_removal_target.take() else {
            return;
        };
        let exact = self
            .configured_providers
            .iter()
            .find(|provider| provider.id == target)
            .map(|provider| provider.id.clone());
        let case_insensitive_matches: Vec<String> = self
            .configured_providers
            .iter()
            .filter(|provider| provider.id.eq_ignore_ascii_case(&target))
            .map(|provider| provider.id.clone())
            .collect();
        let selected = exact.or_else(|| match case_insensitive_matches.as_slice() {
            [provider_id] => Some(provider_id.clone()),
            _ => None,
        });
        if let Some(provider_id) = selected {
            self.select_configured_provider(Some(provider_id.clone()));
            self.pending_provider_removal = Some(provider_id);
        } else {
            self.select_configured_provider(None);
            self.notice = Some(Err(language::text(
                language,
                "agent_settings_provider_remove_target_unavailable",
            )
            .replace("{provider}", &target)));
        }
    }

    fn select_configured_provider(&mut self, provider_id: Option<String>) {
        self.selected_configured_provider = provider_id.clone();
        self.pending_provider_removal = None;
        self.provider_form_error = None;
        if let Some(provider) = provider_id.and_then(|id| {
            self.configured_providers
                .iter()
                .find(|provider| provider.id == id)
                .cloned()
        }) {
            self.provider_context_window = provider
                .context_window
                .map_or_else(String::new, |n| n.to_string());
            self.provider_max_tokens = provider
                .max_tokens
                .map_or_else(String::new, |n| n.to_string());
            self.provider_form = provider;
        } else {
            self.provider_context_window.clear();
            self.provider_max_tokens.clear();
            self.provider_form = app_agent::ConfiguredProvider::new_draft();
        }
    }

    fn save_configured_provider(&mut self, language: Language) {
        let context_window = parse_optional_limit(&self.provider_context_window);
        let max_tokens = parse_optional_limit(&self.provider_max_tokens);
        let (Ok(context_window), Ok(max_tokens)) = (context_window, max_tokens) else {
            self.provider_form_error =
                Some(language::text(language, "agent_settings_provider_limit_error").to_owned());
            return;
        };
        if self.provider_form.id.trim().is_empty()
            || self.provider_form.base_url.trim().is_empty()
            || self.provider_form.model_id.trim().is_empty()
        {
            self.provider_form_error =
                Some(language::text(language, "agent_settings_provider_required_error").to_owned());
            return;
        }
        let update_existing = self.selected_configured_provider.is_some();
        if !update_existing
            && self
                .configured_providers
                .iter()
                .any(|provider| provider.id == self.provider_form.id.trim())
        {
            self.provider_form_error =
                Some(language::text(language, "agent_settings_provider_exists_error").to_owned());
            return;
        }
        self.provider_form.context_window = context_window;
        self.provider_form.max_tokens = max_tokens;
        let provider_id = self.provider_form.id.trim().to_owned();
        let draft = self.provider_form.clone();
        self.pending_provider_selection = Some(provider_id);
        self.provider_form_error = None;
        self.run_action(Action::SaveProvider, move || {
            app_agent::save_configured_provider(draft, update_existing)
        });
    }

    fn load(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.loading = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-agent-settings".to_owned())
            .spawn(move || {
                let result: Result<LoadedSettings, String> = (|| {
                    let settings = app_agent::cli::settings::load_settings()
                        .map_err(|error| error.to_string())?;
                    let configured_providers = app_agent::load_configured_providers()?;
                    let (native_extensions, native_extensions_error) =
                        match app_agent::installed_native_extensions() {
                            Ok(extensions) => (extensions, false),
                            Err(_) => (Vec::new(), true),
                        };
                    let (native_packages, native_packages_error) =
                        match app_agent::native_extension_packages() {
                            Ok(packages) => (packages, false),
                            Err(_) => (Vec::new(), true),
                        };
                    let retry_policy = settings.retry_policy();
                    let compaction = settings.compaction_settings();
                    let http_idle_timeout_ms = settings.http_idle_timeout_ms();
                    let mut auth =
                        app_agent::cli::config::read_auth().map_err(|error| error.to_string())?;
                    let default_model = settings.default_provider.zip(settings.default_model);
                    let providers_with_credentials = auth.keys().cloned().collect();
                    for credential in auth.values_mut() {
                        zeroize_credential(credential);
                    }
                    Ok(LoadedSettings {
                        default_model,
                        default_thinking_level: settings.default_thinking_level,
                        default_tools: settings.default_tools,
                        thinking_budgets: settings.thinking_budgets.unwrap_or_default(),
                        retry_enabled: retry_policy.enabled,
                        retry_max_retries: retry_policy.max_retries,
                        retry_base_delay_ms: retry_policy.base_delay_ms,
                        retry_max_agent_delay_ms: retry_policy.max_agent_delay_ms,
                        compaction_enabled: compaction.enabled,
                        compaction_reserve_tokens: compaction.reserve_tokens,
                        compaction_keep_recent_tokens: compaction.keep_recent_tokens,
                        stream_idle_timeout: settings.stream_idle_timeout,
                        http_idle_timeout: settings.http_idle_timeout,
                        http_idle_timeout_ms,
                        http_proxy: Zeroizing::new(settings.http_proxy),
                        shell_command_prefix: settings.shell_command_prefix,
                        cdn_base_url: settings.cdn_base_url,
                        steering_mode: settings
                            .steering_mode
                            .unwrap_or(app_agent::cli::settings::QueueModeSetting::OneAtATime),
                        follow_up_mode: settings
                            .follow_up_mode
                            .unwrap_or(app_agent::cli::settings::QueueModeSetting::OneAtATime),
                        double_escape_action: settings
                            .double_escape_action
                            .map(|action| action.to_ascii_lowercase())
                            .unwrap_or_else(|| "tree".to_owned()),
                        skill_dirs: settings.skill_dirs.unwrap_or_default(),
                        prompt_dirs: settings.prompt_dirs.unwrap_or_default(),
                        providers_with_credentials,
                        configured_providers,
                        native_extensions,
                        native_extensions_error,
                        native_packages,
                        native_packages_error,
                    })
                })();
                let _ = sender.send(result);
            });
    }

    fn save_default(&mut self, provider: String, model: String) {
        self.run_action(Action::SaveDefault, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.default_provider = Some(provider);
            settings.default_model = Some(model);
            app_agent::cli::settings::save_settings(&settings)?;
            Ok(())
        });
    }

    fn save_default_thinking_level(&mut self, thinking_level: Option<String>) {
        self.run_action(Action::SaveDefaultThinkingLevel, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.default_thinking_level = thinking_level;
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_thinking_budgets(&mut self, budgets: app_agent::ai::ThinkingBudgets) {
        self.run_action(Action::SaveThinkingBudgets, move || {
            app_agent::save_global_thinking_budgets(budgets)
        });
    }

    fn save_retry_settings(
        &mut self,
        enabled: bool,
        max_retries: u32,
        base_delay_ms: u64,
        max_agent_delay_ms: u64,
    ) {
        self.run_action(Action::SaveRetrySettings, move || {
            app_agent::save_global_retry_settings(
                enabled,
                max_retries,
                base_delay_ms,
                max_agent_delay_ms,
            )
        });
    }

    fn save_compaction_settings(
        &mut self,
        enabled: bool,
        reserve_tokens: i64,
        keep_recent_tokens: i64,
    ) {
        self.run_action(Action::SaveCompactionSettings, move || {
            app_agent::save_global_compaction_settings(enabled, reserve_tokens, keep_recent_tokens)
        });
    }

    fn save_stream_idle_timeout(&mut self, timeout_seconds: Option<u64>) {
        self.run_action(Action::SaveStreamIdleTimeout, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.stream_idle_timeout = timeout_seconds;
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_http_idle_timeout(&mut self, timeout_ms: Option<i64>) {
        self.run_action(Action::SaveHttpIdleTimeout, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.http_idle_timeout =
                timeout_ms.map(|value| serde_json::Value::Number(value.into()));
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_http_proxy(&mut self, proxy: Option<String>) {
        self.run_action(Action::SaveHttpProxy, move || {
            let proxy = Zeroizing::new(proxy);
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.http_proxy = proxy.as_deref().map(str::to_owned);
            let result = app_agent::cli::settings::save_settings(&settings);
            if let Some(value) = settings.http_proxy.as_mut() {
                value.zeroize();
            }
            result
        });
    }

    fn save_shell_command_prefix(&mut self, prefix: Option<String>) {
        self.run_action(Action::SaveShellCommandPrefix, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.shell_command_prefix = prefix;
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_default_tools(&mut self, default_tools: Option<Vec<String>>) {
        self.run_action(Action::SaveDefaultTools, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.default_tools = default_tools;
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_cdn_base_url(&mut self, cdn_base_url: Option<String>) {
        self.run_action(Action::SaveCdnBaseUrl, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.cdn_base_url = cdn_base_url;
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_queue_modes(
        &mut self,
        steering_mode: app_agent::cli::settings::QueueModeSetting,
        follow_up_mode: app_agent::cli::settings::QueueModeSetting,
    ) {
        self.run_action(Action::SaveQueueModes, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.steering_mode = Some(steering_mode);
            settings.follow_up_mode = Some(follow_up_mode);
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_double_escape_action(&mut self, action: String) {
        self.run_action(Action::SaveDoubleEscapeAction, move || {
            let mut settings =
                app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
            settings.double_escape_action = Some(action);
            app_agent::cli::settings::save_settings(&settings)
        });
    }

    fn save_resource_dirs(&mut self) {
        let skill_dirs = self.skill_dirs.clone();
        let prompt_dirs = self.prompt_dirs.clone();
        self.run_action(Action::SaveResourceDirs, move || {
            app_agent::save_global_resource_dirs(&skill_dirs, &prompt_dirs)
        });
    }

    fn provider_probe_target(&self, models: &[Model]) -> Option<(String, String)> {
        if let Some(provider) = self
            .configured_providers
            .iter()
            .find(|provider| provider.id == self.selected_provider)
        {
            let base_url = if provider.model_base_url.trim().is_empty() {
                &provider.base_url
            } else {
                &provider.model_base_url
            };
            if matches!(
                provider.api.as_str(),
                "anthropic-messages" | "openai-completions" | "openai-responses"
            ) {
                if let Some(base_url) = normalized_probe_url(base_url) {
                    return Some((provider.api.clone(), base_url));
                }
            }
        }
        models
            .iter()
            .find(|model| {
                model.provider == self.selected_provider
                    && matches!(
                        model.api.as_str(),
                        "anthropic-messages" | "openai-completions" | "openai-responses"
                    )
            })
            .and_then(|model| {
                normalized_probe_url(&model.base_url)
                    .map(|base_url| (model.api.as_str().to_owned(), base_url))
            })
    }

    fn start_provider_probe(
        &mut self,
        provider: String,
        api: String,
        base_url: String,
        api_key: Zeroizing<String>,
    ) {
        self.provider_probe_notice = None;
        self.provider_probe_name = Some(provider.clone());
        let (sender, receiver) = mpsc::channel();
        self.provider_probe = Some(receiver);
        let provider_for_worker = provider.clone();
        let spawn = std::thread::Builder::new()
            .name("pi-rust-provider-probe".to_owned())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "Could not start provider probe runtime.".to_owned())
                    .and_then(|runtime| {
                        runtime.block_on(app_agent::cli::provider_probe::test_connection(
                            &api,
                            &base_url,
                            api_key.as_str(),
                        ))
                    });
                let _ = sender.send((provider_for_worker, result));
            });
        if spawn.is_err() {
            self.provider_probe = None;
            self.provider_probe_name = None;
            self.provider_probe_notice = Some((
                provider,
                Err("Could not start provider probe worker.".to_owned()),
            ));
        }
    }

    fn save_credential(&mut self, provider: String, secret: String) {
        self.notice = None;
        let (sender, receiver) = mpsc::channel();
        self.action = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-save-credential".to_owned())
            .spawn(move || {
                let secret = Zeroizing::new(secret);
                let credential = app_agent::cli::config::Credential::ApiKey {
                    key: Some(secret.as_str().to_owned()),
                    env: None,
                };
                let result = app_agent::cli::config::upsert_credential(&provider, credential)
                    .map_err(|error| error.to_string());
                let _ = sender.send(result.map(|()| Action::SaveCredential));
            });
    }

    fn remove_credential(&mut self, provider: String) {
        self.run_action(Action::RemoveCredential, move || {
            app_agent::cli::config::delete_credential(&provider)
                .map(|_| ())
                .map_err(|error| error.to_string())
        });
    }

    fn run_action(
        &mut self,
        action: Action,
        operation: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        self.notice = None;
        let (sender, receiver) = mpsc::channel();
        self.action = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-agent-settings-action".to_owned())
            .spawn(move || {
                let result = operation().map(|()| action);
                let _ = sender.send(result);
            });
    }

    fn check_native_extension_package_update(&mut self, name: String) {
        self.package_update_name = Some(name.clone());
        let (sender, receiver) = mpsc::channel();
        self.package_update_check = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-extension-update-check".to_owned())
            .spawn(move || {
                let result = app_agent::check_prebuilt_native_extension_update(&name);
                let _ = sender.send((name, result));
            });
    }

    fn poll(&mut self) {
        let result = match self.action.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Empty)) | None => None,
            Some(Err(TryRecvError::Disconnected)) => {
                Some(Err("Settings worker stopped unexpectedly.".to_owned()))
            }
        };
        if let Some(result) = result {
            self.action = None;
            let succeeded = result.is_ok();
            if matches!(&result, Ok(Action::SaveProvider)) {
                if let Some(provider_id) = self.pending_provider_selection.take() {
                    self.selected_configured_provider = Some(provider_id);
                }
            } else {
                self.pending_provider_selection = None;
            }
            if matches!(&result, Ok(Action::RemoveProvider)) {
                self.pending_provider_removal = None;
            }
            self.notice = Some(result);
            if succeeded {
                if matches!(
                    &self.notice,
                    Some(Ok(Action::InstallExtensionPackage
                        | Action::UpdateExtensionPackage
                        | Action::UninstallExtensionPackage))
                ) {
                    self.pending_package_action = None;
                    self.package_update_results.clear();
                }
                if !matches!(&self.notice, Some(Ok(Action::SaveHttpProxy))) {
                    self.settings_changed = true;
                }
                self.loaded = false;
                self.load();
            }
        }
        match self.package_update_check.as_ref().map(Receiver::try_recv) {
            Some(Ok((name, result))) => {
                self.package_update_check = None;
                self.package_update_name = None;
                self.package_update_results.insert(name, result);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.package_update_check = None;
                if let Some(name) = self.package_update_name.take() {
                    self.package_update_results.insert(
                        name,
                        Err("Extension update check worker stopped unexpectedly.".to_owned()),
                    );
                }
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }

    fn poll_provider_probe(&mut self) {
        match self.provider_probe.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => {
                self.provider_probe = None;
                self.provider_probe_name = None;
                if result.0 == self.selected_provider {
                    self.provider_probe_notice = Some(result);
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.provider_probe = None;
                let provider = self.provider_probe_name.take().unwrap_or_default();
                if provider == self.selected_provider {
                    self.provider_probe_notice = Some((
                        provider,
                        Err("Provider probe worker stopped unexpectedly.".to_owned()),
                    ));
                }
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }

    pub(crate) fn clear_secret(&mut self, context: &egui::Context) {
        self.api_key.zeroize();
        self.http_proxy_visible = false;
        context.data_mut(|data| {
            data.remove::<egui::text_edit::TextEditState>(egui::Id::new(API_KEY_FIELD_ID))
        });
        context.data_mut(|data| {
            data.remove::<egui::text_edit::TextEditState>(egui::Id::new(HTTP_PROXY_FIELD_ID))
        });
    }

    pub(crate) fn take_settings_changed(&mut self) -> bool {
        std::mem::take(&mut self.settings_changed)
    }
}

impl Drop for AgentSettingsPanel {
    fn drop(&mut self) {
        self.api_key.zeroize();
        self.http_proxy.zeroize();
    }
}

fn normalized_probe_url(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(url.to_string())
}

fn provider_choices(models: &[Model], configured: &BTreeSet<String>) -> Vec<String> {
    models
        .iter()
        .map(|model| model.provider.clone())
        .chain(configured.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn zeroize_credential(credential: &mut app_agent::cli::config::Credential) {
    match credential {
        app_agent::cli::config::Credential::ApiKey { key, env } => {
            if let Some(key) = key {
                key.zeroize();
            }
            if let Some(env) = env {
                for value in env.values_mut() {
                    value.zeroize();
                }
            }
        }
        app_agent::cli::config::Credential::Oauth {
            access, refresh, ..
        } => {
            access.zeroize();
            refresh.zeroize();
        }
    }
}

fn parse_optional_limit(value: &str) -> Result<Option<u64>, ()> {
    let value = value.trim();
    if value.is_empty() {
        Ok(None)
    } else {
        value.parse::<u64>().map(Some).map_err(|_| ())
    }
}
