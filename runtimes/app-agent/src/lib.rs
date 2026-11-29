//! Integration facade for the pinned pi-rust coding-agent runtime.
//!
//! The UI and product-specific behavior belong to OSXUtility. This crate keeps
//! the upstream runtime crates available behind one app boundary so UI slices
//! can adopt their real APIs without pulling the terminal interface into the
//! application shell.

pub use rpi_agent as agent;
pub use rpi_ai as ai;
pub use rpi_cli as cli;
pub use rpi_durable as durable;
pub use rpi_extensions as extensions;
pub use rpi_harness as harness;
pub use rpi_plugin_sdk as plugin_sdk;
pub use rpi_runtime as runtime;
pub use rpi_telemetry as telemetry;
pub use rpi_tools as tools;
pub use rpi_tui as tui;

mod chat;
mod chat_plan_todo_item;
mod chat_plan_todo_plan;
mod chat_plan_todo_state;
mod chat_plan_todo_update;
mod extension_diagnostic;
mod extension_diagnostic_buffer;
mod extension_diagnostic_kind;
mod native_extension;
mod native_extension_packages;
mod native_extension_trust;
mod native_oauth;
mod native_renderers;
mod project_trust;
mod provider_settings;
mod resource_settings;
mod session_import;
mod tool_approval;
pub use chat::{
    builtin_chat_tool_names, pi_tools_selector_names, start_chat, start_chat_in,
    start_chat_in_with_context, start_chat_in_with_context_and_options,
    start_chat_in_with_context_and_options_and_waker,
    start_chat_in_with_context_and_request_timeout, validate_project_resource_paths,
    validate_project_resource_paths_with_context, ChatBashFailureKind, ChatBashToolDetails,
    ChatClient, ChatEvent, ChatExportFormat, ChatExtensionCapabilitySummary, ChatExtensionCommand,
    ChatExtensionCommandActivity, ChatExtensionCommandActivityState, ChatExtensionPetAnimal,
    ChatExtensionPetMood, ChatExtensionPetStatus, ChatExtensionTheme, ChatFailure, ChatMessage,
    ChatPromptTemplate, ChatQueueKind, ChatQueueRestoreMessage, ChatQueuedMessage,
    ChatResourceReloadResult, ChatResources, ChatRole, ChatSessionInfo, ChatSessionTarget,
    ChatSkill, ChatStartupOptions, ChatToolExecution, ChatToolExecutionStatus, ChatToolState,
    ChatTreeTarget, ChatUsage, ChatUsageDetails,
};
pub use chat_plan_todo_item::ChatPlanTodoItem;
pub use chat_plan_todo_plan::ChatPlanTodoPlan;
pub use chat_plan_todo_state::ChatPlanTodoState;
pub use chat_plan_todo_update::ChatPlanTodoUpdate;
pub use extension_diagnostic::ChatExtensionDiagnostic;
pub use extension_diagnostic_kind::ChatExtensionDiagnosticKind;
pub use native_extension::NativeExtension;
pub use native_extension_packages::{
    canonicalize_native_extension_source_path, check_prebuilt_native_extension_update,
    install_native_extension_from_path, install_native_extension_from_source,
    install_prebuilt_native_extension, native_extension_packages,
    uninstall_native_extension_package, validate_prebuilt_extension_cdn_base_url,
    NativeExtensionPackage,
};
pub use native_extension_trust::{
    approved_native_extensions, installed_native_extensions, set_native_extension_approval,
};
pub use native_oauth::{ChatOAuthFailure, ChatOAuthPrompt, ChatOAuthProvider};
pub use native_renderers::{
    ChatExtensionRenderKind, ChatExtensionRenderRequest, ChatExtensionRenderResult,
};
pub use project_trust::{set_workspace_trust, set_workspace_trust_decision, workspace_is_trusted};
pub use provider_settings::{
    load_configured_providers, remove_configured_provider, save_configured_provider,
    ConfiguredProvider,
};
pub use resource_settings::{
    save_global_compaction_settings, save_global_resource_dirs, save_global_retry_settings,
    save_global_thinking_budgets,
};
pub use tool_approval::{ExtensionToolActivity, ExtensionToolActivityState, ToolApprovalRequest};

/// Returns the model catalog resolved by pi-rust from its local configuration.
pub fn catalog_all() -> Result<Vec<ai::Model>, cli::config::ConfigError> {
    cli::provider::catalog_all(&cli::config::AgentHome::process())
}
