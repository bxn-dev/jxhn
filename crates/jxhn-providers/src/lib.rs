//! Provider adapters hiding Rig and HTTP-specific types.

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use futures::StreamExt;
use jxhn_core::{
    AgentEvent, AgentEventSender, AgentRequest, BackendError, BackendHealth, ChatBackend,
    ModelInfo, Role,
};
use reqwest::{Client, StatusCode};
use rig_core::{
    client::{CompletionClient, Nothing},
    completion::{CompletionModel, GetTokenUsage, Message as RigMessage},
    providers::chatgpt,
    streaming::StreamedAssistantContent,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug)]
pub struct OllamaBackend {
    base_url: String,
    api_key: Option<String>,
    http: Client,
}

impl OllamaBackend {
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> Result<Self, BackendError> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        reqwest::Url::parse(&base_url)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        // Keep Rig's current provider construction exercised at this boundary.
        let _rig_client = rig_core::providers::ollama::Client::new(Nothing)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        Ok(Self {
            base_url,
            api_key,
            http: Client::new(),
        })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let request = self
            .http
            .request(method, format!("{}{path}", self.base_url))
            .timeout(Duration::from_secs(30));
        match &self.api_key {
            Some(key) => request.bearer_auth(key),
            None => request,
        }
    }
}

#[derive(Deserialize)]
struct Tags {
    models: Vec<Tag>,
}
#[derive(Deserialize)]
struct Tag {
    name: String,
}

fn normalize_status(status: StatusCode, body: &str) -> BackendError {
    let summary: String = body.chars().take(256).collect();
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => BackendError::AuthenticationRequired,
        StatusCode::NOT_FOUND => BackendError::ModelNotFound(summary),
        _ => BackendError::Rejected(format!("HTTP {status}: {summary}")),
    }
}

#[async_trait]
impl ChatBackend for OllamaBackend {
    fn id(&self) -> &str {
        "ollama"
    }
    fn display_name(&self) -> &str {
        "Ollama"
    }

    async fn health(&self) -> Result<BackendHealth, BackendError> {
        match self.request(reqwest::Method::GET, "/api/tags").send().await {
            Ok(response) if response.status().is_success() => Ok(BackendHealth::Ready),
            Ok(response) => Ok(BackendHealth::Unreachable(format!(
                "HTTP {}",
                response.status()
            ))),
            Err(error) => Ok(BackendHealth::Unreachable(error.to_string())),
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        let response = self
            .request(reqwest::Method::GET, "/api/tags")
            .send()
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(normalize_status(
                status,
                &response.text().await.unwrap_or_default(),
            ));
        }
        let tags: Tags = response
            .json()
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        Ok(tags
            .models
            .into_iter()
            .map(|model| ModelInfo {
                display_name: model.name.clone(),
                id: model.name,
                tools: None,
            })
            .collect())
    }

    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError> {
        events
            .send(AgentEvent::RunStarted)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        let messages: Vec<Value> = request.messages.into_iter().map(|message| json!({
            "role": match message.role { Role::System => "system", Role::User => "user", Role::Assistant => "assistant", Role::Tool => "tool" },
            "content": message.content,
        })).collect();
        let response = self
            .request(reqwest::Method::POST, "/api/chat")
            .json(&json!({"model": request.model, "messages": messages, "stream": true}))
            .send()
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(normalize_status(
                status,
                &response.text().await.unwrap_or_default(),
            ));
        }
        let mut bytes = response.bytes_stream();
        let mut pending = String::new();
        loop {
            tokio::select! {
                () = cancellation.cancelled() => {
                    events.send(AgentEvent::RunCancelled).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    return Ok(());
                }
                chunk = bytes.next() => match chunk {
                    Some(Ok(chunk)) => {
                        pending.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(newline) = pending.find('\n') {
                            let line: String = pending.drain(..=newline).collect();
                            emit_ollama_line(line.trim(), &events).await?;
                        }
                    }
                    Some(Err(error)) => return Err(BackendError::Stream(error.to_string())),
                    None => break,
                }
            }
        }
        if !pending.trim().is_empty() {
            emit_ollama_line(pending.trim(), &events).await?;
        }
        events
            .send(AgentEvent::RunFinished)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        Ok(())
    }
}

async fn emit_ollama_line(line: &str, events: &AgentEventSender) -> Result<(), BackendError> {
    let value: Value =
        serde_json::from_str(line).map_err(|error| BackendError::Stream(error.to_string()))?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(BackendError::Rejected(error.chars().take(256).collect()));
    }
    if let Some(text) = value
        .pointer("/message/content")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        events
            .send(AgentEvent::TextDelta(text.into()))
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
    }
    if let (Some(input), Some(output)) = (
        value.get("prompt_eval_count").and_then(Value::as_u64),
        value.get("eval_count").and_then(Value::as_u64),
    ) {
        events
            .send(AgentEvent::UsageUpdated {
                input_tokens: input,
                output_tokens: output,
            })
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
    }
    Ok(())
}

const CODEX_MODELS_URL: &str = "https://chatgpt.com/backend-api/codex/models";
const CURRENT_CODEX_MODELS: [&str; 7] = [
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.5",
    "gpt-5.3-codex-spark",
    "gpt-5.4",
    "gpt-5.4-mini",
];

#[derive(Debug, Deserialize)]
struct ChatGptAuthRecord {
    access_token: Option<String>,
    account_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatGptModelsResponse {
    models: Vec<ChatGptModel>,
}

#[derive(Debug, Deserialize)]
struct ChatGptModel {
    slug: String,
    visibility: String,
    priority: i32,
}

#[derive(Clone, Debug)]
pub struct ChatGptBackend {
    auth_file: PathBuf,
    client: chatgpt::Client,
    http: Client,
}

impl ChatGptBackend {
    pub fn new(auth_file: PathBuf) -> Result<Self, BackendError> {
        let client = chatgpt::Client::builder()
            .oauth()
            .auth_file(&auth_file)
            .build()
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        Ok(Self {
            auth_file,
            client,
            http: Client::new(),
        })
    }

    async fn fetch_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        self.client
            .authorize()
            .await
            .map_err(|error| BackendError::Rejected(error.to_string()))?;
        let auth: ChatGptAuthRecord = serde_json::from_slice(
            &std::fs::read(&self.auth_file)
                .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?,
        )
        .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        let access_token = auth
            .access_token
            .ok_or(BackendError::AuthenticationRequired)?;
        let mut request = self
            .http
            .get(format!(
                "{CODEX_MODELS_URL}?client_version={}",
                env!("CARGO_PKG_VERSION")
            ))
            .bearer_auth(access_token);
        if let Some(account_id) = auth.account_id {
            request = request.header("ChatGPT-Account-Id", account_id);
        }
        let response = request
            .send()
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        if !status.is_success() {
            return Err(normalize_status(status, &body));
        }
        parse_chatgpt_models(&body)
    }

    pub async fn login(&self) -> Result<(), BackendError> {
        self.client
            .authorize()
            .await
            .map_err(|error| BackendError::Rejected(error.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.auth_file, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        }
        Ok(())
    }

    pub fn logout(&self) -> Result<(), BackendError> {
        match std::fs::remove_file(&self.auth_file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(BackendError::InvalidConfiguration(error.to_string())),
        }
    }
}

fn model_info(id: &str) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        display_name: id.into(),
        tools: None,
    }
}

fn parse_chatgpt_models(body: &str) -> Result<Vec<ModelInfo>, BackendError> {
    let mut response: ChatGptModelsResponse = serde_json::from_str(body)
        .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    response.models.retain(|model| model.visibility == "list");
    response.models.sort_by_key(|model| model.priority);
    Ok(response
        .models
        .into_iter()
        .map(|model| model_info(&model.slug))
        .collect())
}

#[async_trait]
impl ChatBackend for ChatGptBackend {
    fn id(&self) -> &str {
        "chatgpt"
    }

    fn display_name(&self) -> &str {
        "Codex OAuth"
    }

    async fn health(&self) -> Result<BackendHealth, BackendError> {
        Ok(if self.auth_file.is_file() {
            BackendHealth::Ready
        } else {
            BackendHealth::AuthenticationRequired
        })
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        if self.auth_file.is_file()
            && let Ok(models) = self.fetch_models().await
            && !models.is_empty()
        {
            return Ok(models);
        }
        Ok(CURRENT_CODEX_MODELS.into_iter().map(model_info).collect())
    }

    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError> {
        events
            .send(AgentEvent::RunStarted)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        let mut messages = request
            .messages
            .into_iter()
            .map(|message| match message.role {
                Role::System => RigMessage::system(message.content),
                Role::Assistant => RigMessage::assistant(message.content),
                Role::User | Role::Tool => RigMessage::user(message.content),
            })
            .collect::<Vec<_>>();
        let prompt = messages.pop().ok_or_else(|| {
            BackendError::InvalidConfiguration("chat request has no messages".into())
        })?;
        let model = self.client.completion_model(request.model);
        let completion = model.completion_request(prompt).messages(messages).build();
        let mut stream = tokio::select! {
            () = cancellation.cancelled() => {
                events.send(AgentEvent::RunCancelled).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                return Ok(());
            }
            stream = model.stream(completion) => stream.map_err(|error| BackendError::Stream(error.to_string()))?,
        };
        loop {
            tokio::select! {
                () = cancellation.cancelled() => {
                    stream.cancel();
                    events.send(AgentEvent::RunCancelled).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    return Ok(());
                }
                item = stream.next() => match item {
                    Some(Ok(StreamedAssistantContent::Text(text))) => {
                        events.send(AgentEvent::TextDelta(text.text)).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    }
                    Some(Ok(StreamedAssistantContent::ReasoningDelta { reasoning, .. })) => {
                        events.send(AgentEvent::ReasoningDelta(reasoning)).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    }
                    Some(Ok(StreamedAssistantContent::Final(response))) => {
                        let usage = response.token_usage();
                        events.send(AgentEvent::UsageUpdated {
                            input_tokens: usage.input_tokens,
                            output_tokens: usage.output_tokens,
                        }).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(BackendError::Stream(error.to_string())),
                    None => break,
                }
            }
        }
        events
            .send(AgentEvent::RunFinished)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        Ok(())
    }
}

/// OpenAI-compatible adapter for a managed loopback llama-server.
#[derive(Clone, Debug)]
pub struct LlamaCppBackend {
    base_url: String,
    http: Client,
}

impl LlamaCppBackend {
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            http: Client::new(),
        }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base_url))
            .timeout(Duration::from_secs(30))
    }
}

#[derive(Deserialize)]
struct OpenAiModels {
    data: Vec<OpenAiModel>,
}

#[derive(Deserialize)]
struct OpenAiModel {
    id: String,
}

#[async_trait]
impl ChatBackend for LlamaCppBackend {
    fn id(&self) -> &str {
        "llama-cpp"
    }

    fn display_name(&self) -> &str {
        "llama.cpp"
    }

    async fn health(&self) -> Result<BackendHealth, BackendError> {
        match self.request(reqwest::Method::GET, "/health").send().await {
            Ok(response) if response.status().is_success() => Ok(BackendHealth::Ready),
            Ok(response) => Ok(BackendHealth::Unreachable(format!(
                "HTTP {}",
                response.status()
            ))),
            Err(error) => Ok(BackendHealth::Unreachable(error.to_string())),
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        let response = self
            .request(reqwest::Method::GET, "/v1/models")
            .send()
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(normalize_status(
                status,
                &response.text().await.unwrap_or_default(),
            ));
        }
        let models: OpenAiModels = response
            .json()
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        Ok(models
            .data
            .into_iter()
            .map(|model| ModelInfo {
                display_name: model.id.clone(),
                id: model.id,
                tools: None,
            })
            .collect())
    }

    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError> {
        events
            .send(AgentEvent::RunStarted)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        let messages: Vec<Value> = request
            .messages
            .into_iter()
            .map(|message| {
                json!({
                    "role": match message.role {
                        Role::System => "system",
                        Role::User => "user",
                        Role::Assistant => "assistant",
                        Role::Tool => "tool",
                    },
                    "content": message.content,
                })
            })
            .collect();
        let response = self
            .request(reqwest::Method::POST, "/v1/chat/completions")
            .json(&json!({
                "model": request.model,
                "messages": messages,
                "stream": true,
                "stream_options": {"include_usage": true},
            }))
            .send()
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(normalize_status(
                status,
                &response.text().await.unwrap_or_default(),
            ));
        }
        let mut chunks = response.bytes_stream();
        let mut pending = String::new();
        loop {
            tokio::select! {
                () = cancellation.cancelled() => {
                    events.send(AgentEvent::RunCancelled).await.map_err(|error| BackendError::Stream(error.to_string()))?;
                    return Ok(());
                }
                chunk = chunks.next() => match chunk {
                    Some(Ok(chunk)) => {
                        pending.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(newline) = pending.find('\n') {
                            let line: String = pending.drain(..=newline).collect();
                            emit_openai_line(line.trim(), &events).await?;
                        }
                    }
                    Some(Err(error)) => return Err(BackendError::Stream(error.to_string())),
                    None => break,
                }
            }
        }
        events
            .send(AgentEvent::RunFinished)
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
        Ok(())
    }
}

async fn emit_openai_line(line: &str, events: &AgentEventSender) -> Result<(), BackendError> {
    let Some(data) = line.strip_prefix("data: ") else {
        return Ok(());
    };
    if data == "[DONE]" {
        return Ok(());
    }
    let value: Value =
        serde_json::from_str(data).map_err(|error| BackendError::Stream(error.to_string()))?;
    if let Some(text) = value
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        events
            .send(AgentEvent::TextDelta(text.into()))
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
    }
    if let (Some(input), Some(output)) = (
        value
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64),
        value
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64),
    ) {
        events
            .send(AgentEvent::UsageUpdated {
                input_tokens: input,
                output_tokens: output,
            })
            .await
            .map_err(|error| BackendError::Stream(error.to_string()))?;
    }
    Ok(())
}

// Rust guideline compliant 2026-02-21

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::{Message, Role};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };

    #[test]
    fn parses_visible_codex_models_by_priority() -> Result<(), Box<dyn std::error::Error>> {
        let models = parse_chatgpt_models(
            r#"{"models":[
                {"slug":"hidden","visibility":"hide","priority":0},
                {"slug":"gpt-5.6-luna","visibility":"list","priority":2},
                {"slug":"gpt-5.6-sol","visibility":"list","priority":1}
            ]}"#,
        )?;
        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["gpt-5.6-sol", "gpt-5.6-luna"]
        );
        Ok(())
    }

    #[test]
    fn errors_are_normalized_without_unbounded_body() {
        let error = normalize_status(StatusCode::BAD_REQUEST, &"x".repeat(1000)).to_string();
        assert!(error.len() < 300);
    }

    #[tokio::test]
    async fn lists_ollama_models() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/tags"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"models":[{"name":"qwen"}]})),
            )
            .mount(&server)
            .await;
        let models = OllamaBackend::new(server.uri(), None)?
            .list_models()
            .await?;
        assert_eq!(models[0].id, "qwen");
        Ok(())
    }

    #[tokio::test]
    async fn streams_ollama_text() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_body_raw("{\"message\":{\"content\":\"hi\"}}\n{\"done\":true,\"prompt_eval_count\":2,\"eval_count\":1}\n", "application/x-ndjson"))
            .mount(&server).await;
        let backend = OllamaBackend::new(server.uri(), None)?;
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        backend
            .stream(
                AgentRequest {
                    model: "qwen".into(),
                    messages: vec![Message {
                        role: Role::User,
                        content: "hello".into(),
                    }],
                },
                sender,
                CancellationToken::new(),
            )
            .await?;
        let mut events = Vec::new();
        while let Some(event) = receiver.recv().await {
            events.push(event);
        }
        assert!(events.contains(&AgentEvent::TextDelta("hi".into())));
        assert!(events.contains(&AgentEvent::UsageUpdated {
            input_tokens: 2,
            output_tokens: 1
        }));
        Ok(())
    }
}
