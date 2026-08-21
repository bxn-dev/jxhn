//! Versioned configuration, paths, and SQLite session storage.

use directories::ProjectDirs;
use jxhn_core::{Message, PermissionMode};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    fmt, fs,
    path::{Path, PathBuf},
};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("application directories unavailable")]
    NoDirectories,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}
impl Paths {
    pub fn discover() -> Result<Self, StorageError> {
        let dirs = ProjectDirs::from("dev", "jxhn", "jxhn").ok_or(StorageError::NoDirectories)?;
        Ok(Self {
            config: dirs.config_dir().to_path_buf(),
            data: dirs.data_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
        })
    }
    pub fn create(&self) -> Result<(), StorageError> {
        fs::create_dir_all(&self.config)?;
        fs::create_dir_all(&self.data)?;
        fs::create_dir_all(&self.cache)?;
        Ok(())
    }
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }
    #[must_use]
    pub fn database_file(&self) -> PathBuf {
        self.data.join("jxhn.sqlite3")
    }
}

fn default_version() -> u32 {
    2
}
fn default_selected() -> String {
    String::new()
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_version")]
    pub config_version: u32,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub providers: ProvidersConfig,
    #[serde(default)]
    pub permissions: PermissionsConfig,
    #[serde(default = "default_selected")]
    pub selected_provider: String,
    #[serde(default = "default_selected")]
    pub selected_model: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "yes")]
    pub show_tool_panel: bool,
}
fn default_theme() -> String {
    "default".into()
}
fn yes() -> bool {
    true
}
impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            show_tool_panel: true,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentConfig {
    #[serde(default = "turns")]
    pub max_turns: u32,
    #[serde(default = "calls")]
    pub max_tool_calls: u32,
    #[serde(default = "timeout")]
    pub tool_timeout_seconds: u64,
}
fn turns() -> u32 {
    12
}
fn calls() -> u32 {
    24
}
fn timeout() -> u64 {
    30
}
impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_turns: turns(),
            max_tool_calls: calls(),
            tool_timeout_seconds: timeout(),
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProvidersConfig {
    #[serde(default)]
    pub openai: OpenAiConfig,
    #[serde(default)]
    pub ollama: OllamaConfig,
    #[serde(default)]
    pub llama_cpp: LlamaConfig,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct OpenAiConfig {
    #[serde(default = "openai_url")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
}

fn openai_url() -> String {
    "https://api.openai.com/v1".into()
}

impl Default for OpenAiConfig {
    fn default() -> Self {
        Self {
            base_url: openai_url(),
            api_key: String::new(),
        }
    }
}

impl fmt::Debug for OpenAiConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct OllamaConfig {
    #[serde(default = "ollama_url")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_model: String,
}

fn ollama_url() -> String {
    "http://127.0.0.1:11434".into()
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            base_url: ollama_url(),
            api_key: String::new(),
            default_model: String::new(),
        }
    }
}

impl fmt::Debug for OllamaConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OllamaConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("default_model", &self.default_model)
            .finish()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LlamaConfig {
    #[serde(default = "context")]
    pub context_size: u32,
    #[serde(default)]
    pub threads: u32,
    #[serde(default = "auto")]
    pub gpu_layers: String,
}
fn context() -> u32 {
    8192
}
fn auto() -> String {
    "auto".into()
}
impl Default for LlamaConfig {
    fn default() -> Self {
        Self {
            context_size: context(),
            threads: 0,
            gpu_layers: auto(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PermissionsConfig {
    #[serde(default = "ask")]
    pub filesystem_read: PermissionMode,
    #[serde(default = "ask")]
    pub filesystem_write: PermissionMode,
    #[serde(default = "ask")]
    pub network: PermissionMode,
    #[serde(default = "deny")]
    pub process_spawn: PermissionMode,
    #[serde(default = "deny")]
    pub dangerous: PermissionMode,
}
fn ask() -> PermissionMode {
    PermissionMode::Ask
}
fn deny() -> PermissionMode {
    PermissionMode::Deny
}
impl Default for PermissionsConfig {
    fn default() -> Self {
        Self {
            filesystem_read: ask(),
            filesystem_write: ask(),
            network: ask(),
            process_spawn: deny(),
            dangerous: deny(),
        }
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: 2,
            ui: UiConfig::default(),
            agent: AgentConfig::default(),
            providers: ProvidersConfig::default(),
            permissions: PermissionsConfig::default(),
            selected_provider: String::new(),
            selected_model: String::new(),
        }
    }
}
impl Config {
    pub fn load_or_create(path: &Path) -> Result<Self, StorageError> {
        if path.exists() {
            secure_private_file(path)?;
            let config: Self = toml::from_str(&fs::read_to_string(path)?)?;
            return Ok(config);
        }
        let config = Self::default();
        write_private(
            path,
            toml::to_string_pretty(&config).expect("config serializes"),
        )?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), StorageError> {
        write_private(
            path,
            toml::to_string_pretty(self).expect("config serializes"),
        )?;
        Ok(())
    }
}

fn write_private(path: &Path, contents: String) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    std::io::Write::write_all(&mut options.open(path)?, contents.as_bytes())?;
    secure_private_file(path)
}

fn secure_private_file(path: &Path) -> Result<(), std::io::Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn prepare_private_file(path: &Path) -> Result<(), std::io::Error> {
    #[cfg(unix)]
    if path != Path::new(":memory:") {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        secure_private_file(path)?;
    }
    Ok(())
}

pub struct Database(Connection);
impl Database {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        prepare_private_file(path)?;
        let db = Self(Connection::open(path)?);
        db.0.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY,title TEXT NOT NULL,provider TEXT NOT NULL,model TEXT NOT NULL); CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY,session_id TEXT NOT NULL,body TEXT NOT NULL,FOREIGN KEY(session_id) REFERENCES sessions(id) ON DELETE CASCADE);")?;
        Ok(db)
    }
    pub fn create_session(
        &self,
        title: &str,
        provider: &str,
        model: &str,
    ) -> Result<Uuid, StorageError> {
        let id = Uuid::new_v4();
        self.0.execute(
            "INSERT INTO sessions VALUES(?1,?2,?3,?4)",
            params![id.to_string(), title, provider, model],
        )?;
        Ok(id)
    }
    pub fn add_message(&self, session: Uuid, message: &Message) -> Result<(), StorageError> {
        self.0.execute(
            "INSERT INTO messages(session_id,body) VALUES(?1,?2)",
            params![session.to_string(), serde_json::to_string(message)?],
        )?;
        Ok(())
    }
    pub fn messages(&self, session: Uuid) -> Result<Vec<Message>, StorageError> {
        let mut statement = self
            .0
            .prepare("SELECT body FROM messages WHERE session_id=?1 ORDER BY id")?;
        let rows = statement.query_map([session.to_string()], |row| row.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::Role;
    #[test]
    fn config_defaults_migrate_missing_version() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.config_version, 2);
    }
    #[test]
    fn config_without_selection_fields_gets_defaults() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.selected_provider, "");
        assert_eq!(config.selected_model, "");
    }
    #[test]
    fn config_selection_roundtrip() {
        let config = Config {
            selected_provider: "ollama".into(),
            selected_model: "llama3".into(),
            ..Config::default()
        };
        let serialized = toml::to_string_pretty(&config).unwrap();
        let deserialized: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized.selected_provider, "ollama");
        assert_eq!(deserialized.selected_model, "llama3");
    }

    #[test]
    fn config_debug_redacts_provider_keys() {
        let mut config = Config::default();
        config.providers.openai.api_key = "openai-secret".into();
        config.providers.ollama.api_key = "ollama-secret".into();
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("openai-secret"));
        assert!(!rendered.contains("ollama-secret"));
    }
    #[cfg(unix)]
    #[test]
    fn loading_existing_config_hardens_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!("jxhn-config-{}.toml", Uuid::new_v4()));
        fs::write(&path, toml::to_string_pretty(&Config::default()).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        Config::load_or_create(&path).unwrap();

        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn database_file_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!("jxhn-database-{}.sqlite3", Uuid::new_v4()));
        let database = Database::open(&path).unwrap();
        drop(database);

        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn database_roundtrip() {
        let db = Database::open(Path::new(":memory:")).unwrap();
        let id = db.create_session("x", "fake", "m").unwrap();
        let message = Message {
            role: Role::User,
            content: "hi".into(),
        };
        db.add_message(id, &message).unwrap();
        let reply = Message {
            role: Role::Assistant,
            content: "hello".into(),
        };
        db.add_message(id, &reply).unwrap();
        assert_eq!(db.messages(id).unwrap(), vec![message, reply]);
    }
}
