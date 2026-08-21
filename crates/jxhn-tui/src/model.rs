//! Typed models for TUI state.

use std::{collections::HashMap, sync::Arc};

use jxhn_core::{AgentEvent, ChatBackend, Role};
use serde_json::Value;

/// A single message in the conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    pub streaming: bool,
    pub reasoning: Option<String>,
}

impl ChatMessage {
    /// Create a new user message.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            streaming: false,
            reasoning: None,
        }
    }

    /// Create a new assistant message, initially empty and streaming.
    #[must_use]
    pub fn assistant() -> Self {
        Self {
            role: Role::Assistant,
            content: String::new(),
            streaming: true,
            reasoning: None,
        }
    }
}

/// Status of a tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Proposed,
    Running,
    Finished,
    Failed,
}

/// A tracked tool call with lifecycle state.
#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub status: ToolStatus,
    pub output: Option<Value>,
    pub error: Option<String>,
}

impl ToolCall {
    /// Create a new proposed tool call.
    #[must_use]
    pub fn proposed(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            arguments,
            status: ToolStatus::Proposed,
            output: None,
            error: None,
        }
    }
}

/// Token usage counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
}

/// Which selector is currently open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectorKind {
    Model,
    Settings,
    Provider,
}

/// The modal that exclusively owns keyboard focus.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ActiveModal {
    /// No modal is open.
    #[default]
    None,
    /// The model or settings selector is open.
    Selector,
    /// The configured-provider menu is open.
    ProviderMenu,
}

/// Non-secret settings that can be staged in the TUI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsValues {
    pub show_tool_panel: bool,
    pub max_turns: u32,
    pub tool_calls: bool,
    pub timeout: u64,
}

/// A selectable settings field rendered as a row in the settings menu.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsField {
    ShowToolPanel,
    MaxTurns,
    ToolCalls,
    Timeout,
    Apply,
}

impl SettingsField {
    /// All settings fields in display order.
    pub const ALL: [SettingsField; 5] = [
        SettingsField::ShowToolPanel,
        SettingsField::MaxTurns,
        SettingsField::ToolCalls,
        SettingsField::Timeout,
        SettingsField::Apply,
    ];

    /// Human-readable label for the field.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::ShowToolPanel => "Tool panel",
            Self::MaxTurns => "Max turns",
            Self::ToolCalls => "Tool calls",
            Self::Timeout => "Timeout",
            Self::Apply => "Apply settings",
        }
    }
}

impl SettingsValues {
    /// Cycle a field through its allowed values.
    pub fn cycle(&mut self, field: SettingsField) {
        match field {
            SettingsField::ShowToolPanel => self.show_tool_panel = !self.show_tool_panel,
            SettingsField::MaxTurns => {
                self.max_turns = match self.max_turns {
                    1 => 5,
                    5 => 10,
                    10 => 20,
                    20 => 50,
                    _ => 1,
                };
            }
            SettingsField::ToolCalls => self.tool_calls = !self.tool_calls,
            SettingsField::Timeout => {
                self.timeout = match self.timeout {
                    5 => 10,
                    10 => 30,
                    30 => 60,
                    60 => 120,
                    _ => 5,
                };
            }
            SettingsField::Apply => {}
        }
    }

    /// Format a row showing the field label and its current value.
    #[must_use]
    pub fn display_row(self, field: SettingsField) -> String {
        match field {
            SettingsField::ShowToolPanel => {
                format!(
                    "Tool panel: {}",
                    if self.show_tool_panel { "on" } else { "off" }
                )
            }
            SettingsField::MaxTurns => format!("Max turns: {}", self.max_turns),
            SettingsField::ToolCalls => format!(
                "Tool calls: {}",
                if self.tool_calls {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
            SettingsField::Timeout => format!("Timeout: {}s", self.timeout),
            SettingsField::Apply => "Apply settings".into(),
        }
    }
}

/// A provider that can be selected without exposing credentials.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderEntry {
    pub id: String,
    pub display_name: String,
    pub configured: bool,
}

/// State for an active selector modal.
#[derive(Clone, Debug)]
pub struct SelectorState {
    pub kind: SelectorKind,
    pub options: Vec<String>,
    pub model_options: Vec<ModelOption>,
    pub index: usize,
    /// The currently-active option marked with a leading bullet, if any.
    pub current_index: Option<usize>,
}

/// A model selection tied to its originating backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelOption {
    /// Index of the originating backend.
    pub backend_index: usize,
    /// Backend-specific model identifier.
    pub model_id: String,
    /// Label shown in the model selector.
    pub display: String,
}

/// Flattens backend model listings into stable, provider-qualified selection options.
#[must_use]
pub fn flatten_model_options(backends: &[(Arc<dyn ChatBackend>, &[String])]) -> Vec<ModelOption> {
    let mut model_counts = HashMap::new();
    for (_, models) in backends {
        for model_id in *models {
            *model_counts.entry(model_id.as_str()).or_insert(0) += 1;
        }
    }

    let model_counts = &model_counts;
    backends
        .iter()
        .enumerate()
        .flat_map(|(backend_index, (backend, models))| {
            models.iter().map(move |model_id| ModelOption {
                backend_index,
                display: if model_counts[model_id.as_str()] > 1 {
                    format!("{}/{model_id}", backend.id())
                } else {
                    model_id.clone()
                },
                model_id: model_id.clone(),
            })
        })
        .collect()
}

/// The current run status of the agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunStatus {
    #[default]
    Ready,
    Streaming,
    Cancelled,
    Failed,
}

/// Derive display text for a role.
#[must_use]
pub fn role_label(role: Role) -> &'static str {
    match role {
        Role::System => "System",
        Role::User => "You",
        Role::Assistant => "Assistant",
        Role::Tool => "Tool",
    }
}

/// Apply an agent event to mutable state containers.
pub fn apply_event(
    messages: &mut Vec<ChatMessage>,
    tools: &mut Vec<ToolCall>,
    usage: &mut TokenUsage,
    status: &mut RunStatus,
    event: AgentEvent,
) {
    match event {
        AgentEvent::RunStarted => {
            *status = RunStatus::Streaming;
            messages.push(ChatMessage::assistant());
        }
        AgentEvent::TextDelta(delta) => {
            if let Some(msg) = messages.last_mut()
                && msg.role == Role::Assistant
            {
                msg.content.push_str(&delta);
            }
        }
        AgentEvent::ReasoningDelta(delta) => {
            if let Some(msg) = messages.last_mut()
                && msg.role == Role::Assistant
            {
                msg.reasoning
                    .get_or_insert_with(String::new)
                    .push_str(&delta);
            }
        }
        AgentEvent::ToolCallProposed {
            id,
            name,
            arguments,
        } => {
            tools.push(ToolCall::proposed(id, name, arguments));
        }
        AgentEvent::ToolCallStarted { id, .. } => {
            if let Some(tool) = tools.iter_mut().find(|t| t.id == id) {
                tool.status = ToolStatus::Running;
            }
        }
        AgentEvent::ToolCallFinished { id, output } => {
            if let Some(tool) = tools.iter_mut().find(|t| t.id == id) {
                tool.status = ToolStatus::Finished;
                tool.output = Some(output);
            }
        }
        AgentEvent::ToolCallFailed { id, message } => {
            if let Some(tool) = tools.iter_mut().find(|t| t.id == id) {
                tool.status = ToolStatus::Failed;
                tool.error = Some(message);
            }
        }
        AgentEvent::UsageUpdated {
            input_tokens,
            output_tokens,
        } => {
            usage.input = input_tokens;
            usage.output = output_tokens;
        }
        AgentEvent::RunCancelled => {
            *status = RunStatus::Cancelled;
            if let Some(msg) = messages.last_mut() {
                msg.streaming = false;
            }
        }
        AgentEvent::RunFailed(_) => {
            *status = RunStatus::Failed;
            if let Some(msg) = messages.last_mut() {
                msg.streaming = false;
            }
        }
        AgentEvent::RunFinished => {
            *status = RunStatus::Ready;
            if let Some(msg) = messages.last_mut() {
                msg.streaming = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{future::Future, pin::Pin, sync::Arc};

    use jxhn_core::{
        AgentEventSender, AgentRequest, BackendError, BackendHealth, ChatBackend, ModelInfo,
    };
    use tokio_util::sync::CancellationToken;

    use super::flatten_model_options;

    struct TestBackend(&'static str);

    impl ChatBackend for TestBackend {
        fn id(&self) -> &str {
            self.0
        }

        fn display_name(&self) -> &str {
            self.0
        }

        fn health<'life0, 'async_trait>(
            &'life0 self,
        ) -> Pin<Box<dyn Future<Output = Result<BackendHealth, BackendError>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async { unreachable!() })
        }

        fn list_models<'life0, 'async_trait>(
            &'life0 self,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<ModelInfo>, BackendError>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async { unreachable!() })
        }

        fn stream<'life0, 'async_trait>(
            &'life0 self,
            _request: AgentRequest,
            _events: AgentEventSender,
            _cancellation: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<(), BackendError>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async { unreachable!() })
        }
    }

    #[test]
    fn same_model_id_across_providers() {
        let ollama: Arc<dyn ChatBackend> = Arc::new(TestBackend("ollama"));
        let chatgpt: Arc<dyn ChatBackend> = Arc::new(TestBackend("chatgpt"));
        let models = ["chat".to_owned()];
        let options = flatten_model_options(&[(ollama, &models), (chatgpt, &models)]);

        assert_eq!(options.len(), 2);
        assert_eq!(options[0].display, "ollama/chat");
        assert_eq!(options[1].display, "chatgpt/chat");
        assert_ne!(options[0].backend_index, options[1].backend_index);
    }

    #[test]
    fn ordering_is_stable_and_deterministic() {
        let ollama: Arc<dyn ChatBackend> = Arc::new(TestBackend("ollama"));
        let chatgpt: Arc<dyn ChatBackend> = Arc::new(TestBackend("chatgpt"));
        let ollama_models = ["llama3".to_owned(), "chat".to_owned()];
        let chatgpt_models = ["chat".to_owned(), "gpt-4o".to_owned()];
        let backends = [(ollama, &ollama_models[..]), (chatgpt, &chatgpt_models[..])];

        let expected = flatten_model_options(&backends);
        assert_eq!(expected, flatten_model_options(&backends));
        assert_eq!(
            expected
                .iter()
                .map(|option| &option.model_id)
                .collect::<Vec<_>>(),
            ["llama3", "chat", "chat", "gpt-4o"]
        );
    }

    #[test]
    fn unique_model_id_no_prefix() {
        let ollama: Arc<dyn ChatBackend> = Arc::new(TestBackend("ollama"));
        let models = ["llama3".to_owned()];
        let options = flatten_model_options(&[(ollama, &models)]);

        assert_eq!(options[0].display, "llama3");
    }

    #[test]
    fn model_option_resolves_backend() {
        let ollama: Arc<dyn ChatBackend> = Arc::new(TestBackend("ollama"));
        let chatgpt: Arc<dyn ChatBackend> = Arc::new(TestBackend("chatgpt"));
        let ollama_models = ["llama3".to_owned()];
        let chatgpt_models = ["gpt-4o".to_owned()];
        let backends = [(ollama, &ollama_models[..]), (chatgpt, &chatgpt_models[..])];
        let options = flatten_model_options(&backends);

        assert_eq!(backends[options[0].backend_index].0.id(), "ollama");
        assert_eq!(backends[options[1].backend_index].0.id(), "chatgpt");
    }
}

// Rust guideline compliant 2026-02-21
