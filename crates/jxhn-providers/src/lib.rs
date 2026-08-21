//! Provider adapters hiding Rig and HTTP-specific types.

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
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
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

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
        let path = if self.base_url.ends_with("/api") {
            path.strip_prefix("/api").unwrap_or(path)
        } else {
            path
        };
        let request = self
            .http
            .request(method, format!("{}{path}", self.base_url));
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

async fn send_stream_request(
    request: reqwest::RequestBuilder,
    events: &AgentEventSender,
    cancellation: &CancellationToken,
) -> Result<Option<reqwest::Response>, BackendError> {
    tokio::select! {
        () = cancellation.cancelled() => {
            events.send(AgentEvent::RunCancelled).await.map_err(|error| BackendError::Stream(error.to_string()))?;
            Ok(None)
        }
        response = tokio::time::timeout(Duration::from_secs(30), request.send()) => {
            let response = response.map_err(|_| BackendError::Timeout)?
                .map_err(|error| BackendError::Unreachable(error.to_string()))?;
            Ok(Some(response))
        }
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
        match self
            .request(reqwest::Method::GET, "/api/tags")
            .timeout(Duration::from_secs(30))
            .send()
            .await
        {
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
            .timeout(Duration::from_secs(30))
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
        let request = self
            .request(reqwest::Method::POST, "/api/chat")
            .json(&json!({"model": request.model, "messages": messages, "stream": true}));
        let Some(response) = send_stream_request(request, &events, &cancellation).await? else {
            return Ok(());
        };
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
const CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const CODEX_AUTHORIZE_URL: &str = "https://auth.openai.com/oauth/authorize";
const CODEX_TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const CODEX_REDIRECT_URI: &str = "http://localhost:1455/auth/callback";
const CODEX_LOGIN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CURRENT_CODEX_MODELS: [&str; 7] = [
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.5",
    "gpt-5.3-codex-spark",
    "gpt-5.4",
    "gpt-5.4-mini",
];

#[derive(Debug, Default, Deserialize, Serialize)]
struct ChatGptAuthRecord {
    access_token: Option<String>,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_at: Option<i64>,
    account_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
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
        if auth_file.exists() {
            secure_auth_file(&auth_file)?;
        }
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

    /// Starts the headless device-code login.
    ///
    /// # Errors
    /// Returns an error when OpenAI rejects the login or credentials cannot be saved.
    pub async fn login_device(&self) -> Result<(), BackendError> {
        self.client
            .authorize()
            .await
            .map_err(|error| BackendError::Rejected(error.to_string()))?;
        secure_auth_file(&self.auth_file)?;
        Ok(())
    }

    /// Starts pi-compatible browser login with PKCE and a loopback callback.
    ///
    /// # Errors
    /// Returns an error when the callback, token exchange, or credential save fails.
    pub async fn login_browser(&self) -> Result<(), BackendError> {
        let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = Uuid::new_v4().simple().to_string();
        let mut url = reqwest::Url::parse(CODEX_AUTHORIZE_URL)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", CODEX_CLIENT_ID)
            .append_pair("redirect_uri", CODEX_REDIRECT_URI)
            .append_pair("scope", "openid profile email offline_access")
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("id_token_add_organizations", "true")
            .append_pair("codex_cli_simplified_flow", "true")
            .append_pair("originator", "jxhn");

        let listener = TcpListener::bind(("127.0.0.1", 1455))
            .await
            .map_err(|error| {
                BackendError::InvalidConfiguration(format!(
                    "cannot bind OAuth callback on port 1455: {error}; use device login"
                ))
            })?;
        println!("OpenAI login: {url}");
        let _ = open_browser(url.as_str());
        let (mut socket, _) = tokio::time::timeout(CODEX_LOGIN_TIMEOUT, listener.accept())
            .await
            .map_err(|_| BackendError::Rejected("OpenAI browser login timed out".into()))?
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let mut request = [0_u8; 8192];
        let count = socket
            .read(&mut request)
            .await
            .map_err(|error| BackendError::Unreachable(error.to_string()))?;
        let target = std::str::from_utf8(&request[..count])
            .ok()
            .and_then(|request| request.lines().next())
            .and_then(|line| line.split_whitespace().nth(1))
            .ok_or_else(|| BackendError::Rejected("invalid OAuth callback".into()))?;
        let callback = reqwest::Url::parse(&format!("http://localhost{target}"))
            .map_err(|error| BackendError::Rejected(error.to_string()))?;
        let parameter = |name| {
            callback
                .query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        if parameter("state").as_deref() != Some(state.as_str()) {
            return Err(BackendError::Rejected("OAuth state mismatch".into()));
        }
        let code = parameter("code")
            .ok_or_else(|| BackendError::Rejected("OAuth callback has no code".into()))?;
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<h1>OpenAI login complete</h1><p>You can close this window.</p>")
            .await.map_err(|error| BackendError::Unreachable(error.to_string()))?;

        let body = form_body(&[
            ("grant_type", "authorization_code"),
            ("client_id", CODEX_CLIENT_ID),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", CODEX_REDIRECT_URI),
        ])?;
        let response = self
            .http
            .post(CODEX_TOKEN_URL)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body)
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
        let tokens: OAuthTokenResponse = response
            .json()
            .await
            .map_err(|error| BackendError::Rejected(error.to_string()))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?
            .as_secs() as i64;
        let record = ChatGptAuthRecord {
            access_token: Some(tokens.access_token),
            refresh_token: tokens.refresh_token,
            id_token: tokens.id_token,
            expires_at: tokens.expires_in.map(|seconds| now + seconds),
            account_id: None,
        };
        write_auth_record(&self.auth_file, &record)
    }

    /// Starts the legacy device-code login.
    ///
    /// # Errors
    /// Returns an error when login fails.
    pub async fn login(&self) -> Result<(), BackendError> {
        self.login_device().await
    }

    pub fn logout(&self) -> Result<(), BackendError> {
        match std::fs::remove_file(&self.auth_file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(BackendError::InvalidConfiguration(error.to_string())),
        }
    }
}

fn form_body(pairs: &[(&str, &str)]) -> Result<String, BackendError> {
    let mut url = reqwest::Url::parse("http://localhost")
        .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    url.query_pairs_mut().extend_pairs(pairs.iter().copied());
    Ok(url.query().unwrap_or_default().to_owned())
}

fn open_browser(url: &str) -> bool {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    result.is_ok()
}

fn write_auth_record(
    path: &std::path::Path,
    record: &ChatGptAuthRecord,
) -> Result<(), BackendError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    }
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
        file.write_all(&bytes)
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, bytes)
        .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    secure_auth_file(path)
}

fn secure_auth_file(path: &std::path::Path) -> Result<(), BackendError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| BackendError::InvalidConfiguration(error.to_string()))?;
    }
    Ok(())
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

const CURRENT_OPENAI_MODELS: [&str; 4] = ["gpt-5.4", "gpt-5.4-mini", "gpt-5.3", "gpt-4.1"];

#[derive(Clone, Debug)]
struct OpenAiCompatible {
    base_url: String,
    api_key: Option<String>,
    http: Client,
}

impl OpenAiCompatible {
    fn new(base_url: impl Into<String>, api_key: Option<String>) -> Result<Self, BackendError> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        reqwest::Url::parse(&base_url)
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
            .request(method, format!("{}{path}", self.base_url));
        match &self.api_key {
            Some(key) => request.bearer_auth(key),
            None => request,
        }
    }

    async fn health(&self) -> Result<BackendHealth, BackendError> {
        match self
            .request(reqwest::Method::GET, "/models")
            .timeout(Duration::from_secs(30))
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => Ok(BackendHealth::Ready),
            Ok(response)
                if matches!(
                    response.status(),
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
                ) =>
            {
                Ok(BackendHealth::AuthenticationRequired)
            }
            Ok(response) => Ok(BackendHealth::Unreachable(format!(
                "HTTP {}",
                response.status()
            ))),
            Err(error) => Ok(BackendHealth::Unreachable(error.to_string())),
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        let response = self
            .request(reqwest::Method::GET, "/models")
            .timeout(Duration::from_secs(30))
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
        let request = self
            .request(reqwest::Method::POST, "/chat/completions")
            .json(&json!({
                "model": request.model,
                "messages": messages,
                "stream": true,
                "stream_options": {"include_usage": true},
            }));
        let Some(response) = send_stream_request(request, &events, &cancellation).await? else {
            return Ok(());
        };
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

#[derive(Clone, Debug)]
pub struct OpenAiBackend(OpenAiCompatible);

impl OpenAiBackend {
    /// Creates an OpenAI API backend.
    ///
    /// # Errors
    /// Returns an error when `base_url` is not a valid URL.
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self, BackendError> {
        Ok(Self(OpenAiCompatible::new(base_url, Some(api_key.into()))?))
    }
}

#[async_trait]
impl ChatBackend for OpenAiBackend {
    fn id(&self) -> &str {
        "openai"
    }
    fn display_name(&self) -> &str {
        "OpenAI API"
    }
    async fn health(&self) -> Result<BackendHealth, BackendError> {
        self.0.health().await
    }
    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        let mut models = self
            .0
            .list_models()
            .await
            .unwrap_or_else(|_| CURRENT_OPENAI_MODELS.into_iter().map(model_info).collect());
        models.retain(|model| {
            model.id.starts_with("gpt-")
                || model.id.starts_with("o1")
                || model.id.starts_with("o3")
                || model.id.starts_with("o4")
        });
        models.sort_by(|left, right| right.id.cmp(&left.id));
        Ok(models)
    }
    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError> {
        self.0.stream(request, events, cancellation).await
    }
}

/// OpenAI-compatible adapter for a managed loopback llama-server.
#[derive(Clone, Debug)]
pub struct LlamaCppBackend(OpenAiCompatible);

impl LlamaCppBackend {
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Self {
        Self(
            OpenAiCompatible::new(
                format!("{}/v1", base_url.into().trim_end_matches('/')),
                None,
            )
            .expect("managed llama.cpp URL is valid"),
        )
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
        self.0.health().await
    }
    async fn list_models(&self) -> Result<Vec<ModelInfo>, BackendError> {
        self.0.list_models().await
    }
    async fn stream(
        &self,
        request: AgentRequest,
        events: AgentEventSender,
        cancellation: CancellationToken,
    ) -> Result<(), BackendError> {
        self.0.stream(request, events, cancellation).await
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

    #[test]
    fn ollama_cloud_base_url_avoids_duplicate_api_segment() -> Result<(), Box<dyn std::error::Error>>
    {
        let request = OllamaBackend::new("https://ollama.com/api", Some("secret".into()))?
            .request(reqwest::Method::GET, "/api/tags")
            .build()?;
        assert_eq!(request.url().as_str(), "https://ollama.com/api/tags");
        assert_eq!(
            request.headers()[reqwest::header::AUTHORIZATION],
            "Bearer secret"
        );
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
