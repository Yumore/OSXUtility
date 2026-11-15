use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{oneshot, Mutex};
use tokio_util::sync::CancellationToken;

use crate::agent::agent_tool::AgentTool;
use crate::agent::error::AgentError;
use crate::agent::types::{AgentToolResult, ToolResultPartial};
use crate::ai::types::Tool;

const MAX_APPROVAL_ARGUMENT_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolApprovalRequest {
    pub id: String,
    pub tool_name: String,
    pub target_path: String,
    pub arguments: String,
}

pub(crate) type ApprovalReplies = Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>;
pub(crate) type ApprovalNotifier = Arc<dyn Fn(ToolApprovalRequest) -> bool + Send + Sync>;

pub(crate) struct ApprovalTool {
    inner: Arc<dyn AgentTool>,
    workspace: PathBuf,
    replies: ApprovalReplies,
    notify: ApprovalNotifier,
}

impl ApprovalTool {
    pub(crate) fn new(
        inner: Arc<dyn AgentTool>,
        workspace: PathBuf,
        replies: ApprovalReplies,
        notify: ApprovalNotifier,
    ) -> Self {
        Self {
            inner,
            workspace,
            replies,
            notify,
        }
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
        let target_path = resolve_workspace_target(&self.workspace, &params)?;
        let arguments = serde_json::to_string_pretty(&params)
            .map_err(|_| AgentError::Tool("Could not prepare the approval preview".into()))?;
        if arguments.len() > MAX_APPROVAL_ARGUMENT_BYTES {
            return Err(AgentError::Tool(
                "Tool arguments exceed the approval preview limit".into(),
            ));
        }

        let (reply, response) = oneshot::channel();
        {
            let mut pending = self.replies.lock().await;
            if pending.contains_key(tool_call_id) {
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
        if !(self.notify)(request) {
            self.replies.lock().await.remove(tool_call_id);
            return Err(AgentError::Tool("The approval panel is unavailable".into()));
        }

        let approved = tokio::select! {
            _ = signal.cancelled() => false,
            reply = response => reply.unwrap_or(false),
        };
        self.replies.lock().await.remove(tool_call_id);
        if !approved {
            return Err(AgentError::Tool(
                "The user denied or cancelled this read operation".into(),
            ));
        }
        if signal.is_cancelled() {
            return Err(AgentError::Abort);
        }
        if resolve_workspace_target(&self.workspace, &params)? != target_path {
            return Err(AgentError::Tool(
                "The requested path changed after approval; request approval again".into(),
            ));
        }
        let mut authorized_params = params;
        let Some(arguments) = authorized_params.as_object_mut() else {
            return Err(AgentError::Tool("Invalid read arguments".into()));
        };
        arguments.insert(
            "path".to_owned(),
            serde_json::Value::String(target_path.to_string_lossy().into_owned()),
        );

        self.inner
            .execute(tool_call_id, authorized_params, signal, on_update)
            .await
    }
}

fn resolve_workspace_target(
    workspace: &Path,
    params: &serde_json::Value,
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
    let canonical = std::fs::canonicalize(&candidate).map_err(|_| {
        AgentError::Tool("The requested path is unavailable in the approved workspace".into())
    })?;
    if !canonical.starts_with(workspace) {
        return Err(AgentError::Tool(
            "The requested path is outside the approved workspace".into(),
        ));
    }
    Ok(canonical)
}
