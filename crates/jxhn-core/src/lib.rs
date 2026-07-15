//! Provider-neutral agent types and runtime coordination.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Normalized event emitted by an agent run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AgentEvent {
    RunStarted,
    TextDelta(String),
    ReasoningDelta(String),
    ToolCallProposed {
        id: String,
        name: String,
        arguments: Value,
    },
    ToolCallStarted {
        id: String,
        name: String,
    },
    ToolCallFinished {
        id: String,
        output: Value,
    },
    ToolCallFailed {
        id: String,
        message: String,
    },
    UsageUpdated {
        input_tokens: u64,
        output_tokens: u64,
    },
    RunCancelled,
    RunFailed(String),
    RunFinished,
}

pub type AgentEventSender = mpsc::Sender<AgentEvent>;

/// Provider-neutral request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentRequest {
    pub model: String,
    pub messages: Vec<Message>,
}

/// Persistable chat message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendHealth {
    Ready,
    AuthenticationRequired,
    Unreachable(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub tools: Option<bool>,
}

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("authentication required")]
    AuthenticationRequired,
    #[error("authentication token expired")]
    TokenExpired,
    #[error("server unreachable: {0}")]
    Unreachable(String),
    #[error("model not found: {0}")]
    ModelNotFound(String),
    #[error("model does not support tools")]
    ToolsUnsupported,
    #[error("request rejected: {0}")]
    Rejected(String),
    #[error("request timed out")]
    Timeout,
    #[error("stream failed: {0}")]
    Stream(String),
    #[error("runtime process exited: {0}")]
    RuntimeExited(String),
    #[error("invalid configuration: {0}")]
    InvalidConfiguration(String),
}

#[async_trait]
pub trait ChatBackend: Send + Sync {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    async fn health(&self) -> Result<BackendHealth, BackendError>;
    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError>;
    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionMode {
    Deny,
    Ask,
    Allow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionSet(pub BTreeMap<String, PermissionMode>);

impl Default for PermissionSet {
    fn default() -> Self {
        Self(BTreeMap::from([
            ("filesystem.read".into(), PermissionMode::Ask),
            ("filesystem.write".into(), PermissionMode::Ask),
            ("network".into(), PermissionMode::Ask),
            ("process.spawn".into(), PermissionMode::Deny),
            ("dangerous".into(), PermissionMode::Deny),
        ]))
    }
}

impl PermissionSet {
    #[must_use]
    pub fn mode(&self, permission: &str) -> PermissionMode {
        self.0
            .get(permission)
            .copied()
            .unwrap_or(PermissionMode::Deny)
    }
}

#[derive(Clone, Debug)]
pub struct ToolContext {
    pub workspace_root: PathBuf,
    pub session_id: Uuid,
    pub cancellation: CancellationToken,
    pub permissions: PermissionSet,
}

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),
    #[error("tool failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn parameters(&self) -> Value;
    fn permissions(&self) -> &'static [&'static str];
    async fn call(&self, args: Value, context: &ToolContext) -> Result<Value, ToolError>;
}

pub type DynTool = Arc<dyn Tool>;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_permission_is_denied() {
        assert_eq!(PermissionSet::default().mode("shell"), PermissionMode::Deny);
    }
}
