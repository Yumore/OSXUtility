use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use tokio::sync::{oneshot, Mutex};
use tokio_util::sync::CancellationToken;

use crate::agent::agent_tool::AgentTool;
use crate::agent::error::AgentError;
use crate::agent::types::{AgentToolResult, ToolResultPartial};
use crate::ai::types::Tool;

const MAX_APPROVAL_ARGUMENT_BYTES: usize = 256 * 1024;
const MAX_EXTENSION_TOOL_NAME_CHARS: usize = 128;

static NEXT_EXTENSION_TOOL_ACTIVITY_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolApprovalRequest {
    pub id: String,
    pub tool_name: String,
    pub target_path: String,
    pub arguments: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionToolActivityState {
    ApprovalPending,
    Running,
    Denied,
    Cancelled,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionToolActivity {
    pub id: u64,
    pub tool_name: String,
    pub state: ExtensionToolActivityState,
    pub execution_ms: Option<u64>,
}

pub(crate) type ApprovalReplies = Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>;
pub(crate) type ApprovalNotifier = Arc<dyn Fn(ToolApprovalRequest) -> bool + Send + Sync>;
pub(crate) type ExtensionActivityNotifier =
    Arc<dyn Fn(ExtensionToolActivity) -> bool + Send + Sync>;

pub(crate) struct ApprovalTool {
    inner: Arc<dyn AgentTool>,
    workspace: PathBuf,
    special_scopes: HashMap<String, String>,
    replies: ApprovalReplies,
    notify: ApprovalNotifier,
    extension_activity: Option<ExtensionActivityNotifier>,
}

impl ApprovalTool {
    pub(crate) fn new(
        inner: Arc<dyn AgentTool>,
        workspace: PathBuf,
        special_scopes: HashMap<String, String>,
        replies: ApprovalReplies,
        notify: ApprovalNotifier,
        extension_activity: Option<ExtensionActivityNotifier>,
    ) -> Self {
        Self {
            inner,
            workspace,
            special_scopes,
            replies,
            notify,
            extension_activity,
        }
    }

    fn report_extension_activity(
        &self,
        id: Option<u64>,
        tool_name: &str,
        state: ExtensionToolActivityState,
        execution_ms: Option<u64>,
    ) {
        let (Some(id), Some(notify)) = (id, self.extension_activity.as_ref()) else {
            return;
        };
        let tool_name = tool_name
            .chars()
            .filter(|character| !character.is_control())
            .take(MAX_EXTENSION_TOOL_NAME_CHARS)
            .collect();
        let _ = notify(ExtensionToolActivity {
            id,
            tool_name,
            state,
            execution_ms,
        });
    }
}

#[async_trait]
impl AgentTool for ApprovalTool {
    fn schema(&self) -> &Tool {
        self.inner.schema()
    }

    fn label(&self) -> &str {
        self.inner.label()
    }

    fn execution_mode(&self) -> crate::agent::types::ToolExecutionMode {
        self.inner.execution_mode()
    }

    fn prepare_arguments(&self, args: serde_json::Value) -> Result<serde_json::Value, AgentError> {
        self.inner.prepare_arguments(args)
    }

    async fn execute(
        &self,
        tool_call_id: &str,
        params: serde_json::Value,
        signal: CancellationToken,
        on_update: Arc<dyn Fn(ToolResultPartial) + Send + Sync>,
    ) -> Result<AgentToolResult, AgentError> {
        let tool_name = self.inner.schema().name.clone();
        let built_in_tool = matches!(
            tool_name.as_str(),
            "read"
                | "ls"
                | "grep"
                | "find"
                | "write"
                | "edit"
                | "bash"
                | "powershell"
                | "durable"
                | "docs"
        );
        let special_scope = self.special_scopes.get(&tool_name);
        let native_extension_tool = !built_in_tool && special_scope.is_some();
        let activity_id = native_extension_tool
            .then(|| NEXT_EXTENSION_TOOL_ACTIVITY_ID.fetch_add(1, Ordering::Relaxed));
        if !built_in_tool && !native_extension_tool {
            return Err(AgentError::Tool(
                "This tool is not enabled for workspace approval".into(),
            ));
        }
        let allow_new_target = tool_name == "write";
        let command_tool = matches!(tool_name.as_str(), "bash" | "powershell");
        let special_tool = matches!(tool_name.as_str(), "durable" | "docs");
        if special_tool && special_scope.is_none() {
            return Err(AgentError::Tool(
                "This tool is missing its approval scope".into(),
            ));
        }
        let mut authorized_params = params;
        if command_tool
            && matches!(
                authorized_params.get("timeout"),
                None | Some(serde_json::Value::Null)
            )
        {
            let Some(arguments) = authorized_params.as_object_mut() else {
                return Err(AgentError::Tool("Invalid command arguments".into()));
            };
            arguments.insert("timeout".to_owned(), serde_json::json!(120.0));
        }
        let target_path = if let Some(scope) = special_scope {
            PathBuf::from(scope)
        } else if command_tool {
            self.workspace.clone()
        } else {
            resolve_workspace_target(&self.workspace, &authorized_params, allow_new_target)?
        };
        let arguments = serde_json::to_string_pretty(&authorized_params)
            .map_err(|_| AgentError::Tool("Could not prepare the approval preview".into()))?;
        if arguments.len() > MAX_APPROVAL_ARGUMENT_BYTES {
            self.report_extension_activity(
                activity_id,
                &tool_name,
                ExtensionToolActivityState::Failed,
                None,
            );
            return Err(AgentError::Tool(
                "Tool arguments exceed the approval preview limit".into(),
            ));
        }

        let (reply, response) = oneshot::channel();
        {
            let mut pending = self.replies.lock().await;
            if pending.contains_key(tool_call_id) {
                drop(pending);
                self.report_extension_activity(
                    activity_id,
                    &tool_name,
                    ExtensionToolActivityState::Failed,
                    None,
                );
                return Err(AgentError::Tool(
                    "Duplicate pending tool approval identifier".into(),
                ));
            }
            pending.insert(tool_call_id.to_owned(), reply);
        }
        let request = ToolApprovalRequest {
            id: tool_call_id.to_owned(),
            tool_name: self.inner.schema().name.clone(),
            target_path: target_path.to_string_lossy().into_owned(),
            arguments,
        };
        self.report_extension_activity(
            activity_id,
            &tool_name,
            ExtensionToolActivityState::ApprovalPending,
            None,
        );
        if !(self.notify)(request) {
            self.replies.lock().await.remove(tool_call_id);
            self.report_extension_activity(
                activity_id,
                &tool_name,
                ExtensionToolActivityState::Failed,
                None,
            );
            return Err(AgentError::Tool("The approval panel is unavailable".into()));
        }

        let approved = tokio::select! {
            _ = signal.cancelled() => false,
            reply = response => reply.unwrap_or(false),
        };
        self.replies.lock().await.remove(tool_call_id);
        if !approved {
            self.report_extension_activity(
                activity_id,
                &tool_name,
                if signal.is_cancelled() {
                    ExtensionToolActivityState::Cancelled
                } else {
                    ExtensionToolActivityState::Denied
                },
                None,
            );
            return Err(AgentError::Tool(
                "The user denied or cancelled this tool operation".into(),
            ));
        }
        if signal.is_cancelled() {
            self.report_extension_activity(
                activity_id,
                &tool_name,
                ExtensionToolActivityState::Cancelled,
                None,
            );
            return Err(AgentError::Abort);
        }
        let current_target = if let Some(scope) = special_scope {
            PathBuf::from(scope)
        } else if command_tool {
            self.workspace.clone()
        } else {
            resolve_workspace_target(&self.workspace, &authorized_params, allow_new_target)?
        };
        if current_target != target_path {
            self.report_extension_activity(
                activity_id,
                &tool_name,
                ExtensionToolActivityState::Failed,
                None,
            );
            return Err(AgentError::Tool(
                "The requested path changed after approval; request approval again".into(),
            ));
        }
        if !command_tool && !special_tool && !native_extension_tool {
            let Some(arguments) = authorized_params.as_object_mut() else {
                return Err(AgentError::Tool("Invalid file arguments".into()));
            };
            arguments.insert(
                "path".to_owned(),
                serde_json::Value::String(target_path.to_string_lossy().into_owned()),
            );
        }

        self.report_extension_activity(
            activity_id,
            &tool_name,
            ExtensionToolActivityState::Running,
            None,
        );
        let execution_started = Instant::now();
        let result = self
            .inner
            .execute(tool_call_id, authorized_params, signal, on_update)
            .await;
        let execution_ms = execution_started
            .elapsed()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let state = match &result {
            Ok(_) => ExtensionToolActivityState::Succeeded,
            Err(AgentError::Abort) => ExtensionToolActivityState::Cancelled,
            Err(_) => ExtensionToolActivityState::Failed,
        };
        self.report_extension_activity(activity_id, &tool_name, state, Some(execution_ms));
        result
    }
}

fn resolve_workspace_target(
    workspace: &Path,
    params: &serde_json::Value,
    allow_new_target: bool,
) -> Result<PathBuf, AgentError> {
    let raw_path = params
        .get("path")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(".");
    let normalized = crate::tools::normalize_tool_path(raw_path);
    if normalized == "~"
        || normalized.starts_with("~/")
        || normalized.starts_with("~\\")
        || normalized.starts_with("file://")
    {
        return Err(AgentError::Tool(
            "Home and file URL paths are not allowed; use a path inside the approved workspace"
                .into(),
        ));
    }
    let supplied = PathBuf::from(normalized);
    let candidate = if supplied.is_absolute() {
        supplied
    } else {
        workspace.join(supplied)
    };
    let candidate = normalize_lexically(&candidate);
    let canonical = if allow_new_target {
        canonicalize_new_target(&candidate)?
    } else {
        std::fs::canonicalize(&candidate).map_err(|_| {
            AgentError::Tool("The requested path is unavailable in the approved workspace".into())
        })?
    };
    if !canonical.starts_with(workspace) {
        return Err(AgentError::Tool(
            "The requested path is outside the approved workspace".into(),
        ));
    }
    if allow_new_target && canonical.is_dir() {
        return Err(AgentError::Tool(
            "The write target must be a file inside the approved workspace".into(),
        ));
    }
    Ok(canonical)
}

fn canonicalize_new_target(candidate: &Path) -> Result<PathBuf, AgentError> {
    let mut probe = candidate.to_path_buf();
    let mut missing = Vec::new();
    loop {
        match std::fs::canonicalize(&probe) {
            Ok(mut canonical) => {
                for component in missing.iter().rev() {
                    canonical.push(component);
                }
                return Ok(canonical);
            }
            Err(_) => {
                if std::fs::symlink_metadata(&probe).is_ok() {
                    return Err(AgentError::Tool(
                        "The write target could not be resolved safely".into(),
                    ));
                }
                let Some(name) = probe.file_name() else {
                    return Err(AgentError::Tool(
                        "The write target is unavailable in the approved workspace".into(),
                    ));
                };
                missing.push(name.to_os_string());
                if !probe.pop() {
                    return Err(AgentError::Tool(
                        "The write target is unavailable in the approved workspace".into(),
                    ));
                }
            }
        }
    }
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if normalized.file_name().is_some() {
                    normalized.pop();
                } else if !path.is_absolute() {
                    normalized.push(component.as_os_str());
                }
            }
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                normalized.push(component.as_os_str());
            }
            std::path::Component::Normal(_) => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

#[test]
fn approval_distinguishes_existing_reads_from_new_workspace_writes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let params = serde_json::json!({"path": "data/item.txt"});
    assert!(resolve_workspace_target(&root, &params, false).is_err());
    let path = resolve_workspace_target(&root, &params, true).unwrap();
    assert_eq!(path, root.join("data").join("item.txt"));
    std::fs::create_dir(root.join("data")).unwrap();
    std::fs::write(&path, b"item").unwrap();
    assert_eq!(resolve_workspace_target(&root, &params, false).unwrap(), path);
    for target in ["data", "../outside", "~/outside"] {
        let params = serde_json::json!({"path": target});
        assert!(resolve_workspace_target(&root, &params, true).is_err());
    }
}

#[cfg(unix)]
#[test]
fn approval_rechecks_the_workspace_after_a_directory_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let params = serde_json::json!({"path": "data/item.txt"});
    std::fs::create_dir(root.join("data")).unwrap();
    assert!(resolve_workspace_target(&root, &params, true).is_ok());
    std::fs::remove_dir(root.join("data")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("data")).unwrap();
    assert!(resolve_workspace_target(&root, &params, true).is_err());
    assert!(!outside.path().join("item.txt").exists());
}
