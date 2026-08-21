use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use jxhn_core::ChatBackend;
use jxhn_providers::{ChatGptBackend, LlamaCppBackend, OllamaBackend, OpenAiBackend};
use jxhn_runtime::{LlamaCppManager, ServerConfig};
use jxhn_storage::{Config, Database, Paths};
use jxhn_tools::ToolRegistry;
use jxhn_tui::{ProviderSetup, RunOutcome};
use std::{fs, path::PathBuf, sync::Arc};

#[derive(Parser)]
#[command(name = "jxhn", version, about = "Local-first modular agent harness")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    Chat,
    Doctor,
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },
    Provider {
        #[command(subcommand)]
        command: ProviderCommand,
    },
    Runtime {
        #[command(subcommand)]
        command: RuntimeCommand,
    },
    Model {
        #[command(subcommand)]
        command: ModelCommand,
    },
    Tool {
        #[command(subcommand)]
        command: ToolCommand,
    },
}
#[derive(Subcommand)]
enum ConfigCommand {
    Path,
}
#[derive(Subcommand)]
enum AuthCommand {
    Login { provider: String },
    Logout { provider: String },
    Status,
}
#[derive(Subcommand)]
enum ProviderCommand {
    Test { provider: String },
}
#[derive(Subcommand)]
enum RuntimeCommand {
    Install {
        runtime: String,
        #[arg(long)]
        yes: bool,
    },
    Status,
    Update {
        runtime: String,
    },
    Uninstall {
        runtime: String,
        #[arg(long)]
        yes: bool,
    },
}
#[derive(Subcommand)]
enum ModelCommand {
    Add { path: PathBuf },
    List,
}
#[derive(Subcommand)]
enum ToolCommand {
    List,
    New { name: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .with_target(false)
        .try_init()
        .ok();
    let cli = Cli::parse();
    let paths = Paths::discover()?;
    paths.create()?;
    let config = Config::load_or_create(&paths.config_file())?;
    let _database = Database::open(&paths.database_file())?;
    match cli.command {
        None | Some(Command::Chat) => run_chat(&paths, &config).await,
        Some(Command::Doctor) => doctor(&paths, &config).await,
        Some(Command::Config {
            command: ConfigCommand::Path,
        }) => {
            println!("{}", paths.config_file().display());
            Ok(())
        }
        Some(Command::Auth { command }) => auth(command, &paths).await,
        Some(Command::Provider {
            command: ProviderCommand::Test { provider },
        }) => provider_test(&provider, &config, &paths).await,
        Some(Command::Runtime { command }) => runtime(command).await,
        Some(Command::Model { command }) => model(command, &paths),
        Some(Command::Tool { command }) => tool(command),
    }
}

async fn run_chat(paths: &Paths, initial: &Config) -> Result<()> {
    let mut config = initial.clone();
    loop {
        if config.selected_provider.is_empty() && !configure_provider(paths, &mut config).await? {
            bail!("provider setup cancelled");
        }
        match run_chat_once(paths, &config).await? {
            RunOutcome::Exit => return Ok(()),
            RunOutcome::Configure => {
                configure_provider(paths, &mut config).await?;
            }
            RunOutcome::Reload => {
                config = Config::load_or_create(&paths.config_file())?;
            }
            RunOutcome::NoBackend => {
                if !configure_provider(paths, &mut config).await? {
                    return Ok(());
                }
            }
        }
    }
}

async fn configure_provider(paths: &Paths, config: &mut Config) -> Result<bool> {
    let setup = jxhn_tui::configure_providers(
        &config.providers.openai.base_url,
        &config.providers.ollama.base_url,
    )?;
    match setup {
        ProviderSetup::OpenAiApi { base_url, api_key } => {
            config.providers.openai.base_url = base_url;
            config.providers.openai.api_key = api_key;
            config.selected_provider = "openai".into();
        }
        ProviderSetup::ChatGptBrowser => {
            ChatGptBackend::new(paths.config.join("chatgpt-auth.json"))?
                .login_browser()
                .await?;
            config.selected_provider = "chatgpt".into();
        }
        ProviderSetup::ChatGptDevice => {
            ChatGptBackend::new(paths.config.join("chatgpt-auth.json"))?
                .login_device()
                .await?;
            config.selected_provider = "chatgpt".into();
        }
        ProviderSetup::Ollama { base_url, api_key } => {
            config.providers.ollama.base_url = base_url;
            config.providers.ollama.api_key = api_key;
            config.selected_provider = "ollama".into();
        }
        ProviderSetup::Cancel => return Ok(false),
    }
    config.selected_model.clear();
    config.save(&paths.config_file())?;
    Ok(true)
}

async fn run_chat_once(paths: &Paths, config: &Config) -> Result<RunOutcome> {
    let mut backends: Vec<(Arc<dyn ChatBackend>, Vec<String>)> = Vec::new();
    let registered = fs::read_to_string(paths.data.join("models.txt"))
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .fold(Vec::new(), |mut models, path| {
            if !models.contains(&path) {
                models.push(path);
            }
            models
        });
    let mut manager = None;
    if !registered.is_empty() {
        let model = select_registered_model(
            &registered,
            &config.selected_provider,
            &config.selected_model,
        )
        .expect("registered models are not empty")
        .clone();
        let mut local = LlamaCppManager::new().context("application directories unavailable")?;
        let binary = match LlamaCppManager::discover() {
            Some(binary) => binary,
            None => {
                eprintln!(
                    "Installing verified llama.cpp {} binary…",
                    jxhn_runtime::LLAMA_CPP_VERSION
                );
                local.install().await?.path
            }
        };
        let server = ServerConfig {
            model: model.clone(),
            context_size: config.providers.llama_cpp.context_size,
            threads: config.providers.llama_cpp.threads,
            gpu_layers: if config.providers.llama_cpp.gpu_layers == "auto" {
                if cfg!(target_os = "macos") { 999 } else { 0 }
            } else {
                config.providers.llama_cpp.gpu_layers.parse().unwrap_or(0)
            },
        };
        let address = local.start(&binary, &server).await?;
        backends.push((
            Arc::new(LlamaCppBackend::new(format!("http://{address}"))),
            registered
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
        ));
        manager = Some(local);
    }

    if !config.providers.openai.api_key.is_empty() {
        let openai = OpenAiBackend::new(
            &config.providers.openai.base_url,
            &config.providers.openai.api_key,
        )?;
        let models = openai
            .list_models()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|model| model.id)
            .collect::<Vec<_>>();
        if !models.is_empty() {
            backends.push((Arc::new(openai), models));
        }
    }

    let ollama_key = (!config.providers.ollama.api_key.is_empty())
        .then(|| config.providers.ollama.api_key.clone());
    let ollama = OllamaBackend::new(&config.providers.ollama.base_url, ollama_key)?;
    let mut ollama_models = ollama
        .list_models()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|model| model.id)
        .collect::<Vec<_>>();
    if !config.providers.ollama.default_model.is_empty() {
        if let Some(index) = ollama_models
            .iter()
            .position(|model| model == &config.providers.ollama.default_model)
        {
            ollama_models.swap(0, index);
        } else {
            ollama_models.insert(0, config.providers.ollama.default_model.clone());
        }
    }
    if !ollama_models.is_empty() {
        backends.push((Arc::new(ollama), ollama_models));
    }

    let chatgpt_auth = paths.config.join("chatgpt-auth.json");
    if chatgpt_auth.is_file() {
        let chatgpt = ChatGptBackend::new(chatgpt_auth)?;
        let models = chatgpt
            .list_models()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|model| model.id)
            .collect::<Vec<_>>();
        if !models.is_empty() {
            backends.push((Arc::new(chatgpt), models));
        }
    }

    if backends.is_empty() {
        return Ok(RunOutcome::NoBackend);
    }
    let initial_index = selected_backend_index(
        &config.selected_provider,
        &config.selected_model,
        backends
            .iter()
            .map(|(backend, models)| (backend.id(), models.as_slice())),
    );
    let provider_id = backends[initial_index].0.id();
    let model_id = &backends[initial_index].1[0];
    if config.selected_provider != provider_id || config.selected_model != *model_id {
        let mut saved = config.clone();
        saved.selected_provider = provider_id.into();
        saved.selected_model = model_id.clone();
        saved.save(&paths.config_file())?;
    }

    let result = jxhn_tui::run(
        backends,
        initial_index,
        config.clone(),
        &paths.config_file(),
        &paths.database_file(),
    )
    .await;
    if let Some(mut manager) = manager {
        manager.stop().await?;
    }
    result
}

fn select_registered_model<'a>(
    models: &'a [PathBuf],
    selected_provider: &str,
    selected_model: &str,
) -> Option<&'a PathBuf> {
    models
        .iter()
        .find(|path| {
            selected_provider == "llama-cpp" && path.display().to_string() == selected_model
        })
        .or_else(|| models.first())
}

fn selected_backend_index<'a>(
    selected_provider: &str,
    selected_model: &str,
    mut backends: impl Iterator<Item = (&'a str, &'a [String])>,
) -> usize {
    if selected_provider.is_empty() {
        return 0;
    }

    backends
        .position(|(provider, models)| {
            provider == selected_provider
                && (selected_model.is_empty() || models.iter().any(|model| model == selected_model))
        })
        .unwrap_or(0)
}

// Rust guideline compliant 2026-02-21
async fn doctor(paths: &Paths, config: &Config) -> Result<()> {
    println!(
        "jxhn doctor\nOS/arch: {}/{}\nconfig: {}\ndata: {}\ncache: {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        paths.config.display(),
        paths.data.display(),
        paths.cache.display()
    );
    println!(
        "Ollama: {:?}",
        OllamaBackend::new(
            &config.providers.ollama.base_url,
            (!config.providers.ollama.api_key.is_empty()).then(|| config
                .providers
                .ollama
                .api_key
                .clone()),
        )?
        .health()
        .await?
    );
    if !config.providers.openai.api_key.is_empty() {
        println!(
            "OpenAI API: {:?}",
            OpenAiBackend::new(
                &config.providers.openai.base_url,
                &config.providers.openai.api_key
            )?
            .health()
            .await?
        );
    }
    println!(
        "ChatGPT auth: {:?}",
        ChatGptBackend::new(paths.config.join("chatgpt-auth.json"))?
            .health()
            .await?
    );
    println!(
        "llama-server: {}",
        LlamaCppManager::discover()
            .map_or_else(|| "not found".into(), |path| path.display().to_string())
    );
    for program in ["cmake", if cfg!(windows) { "cl.exe" } else { "cc" }] {
        println!(
            "{program}: {}",
            find_program(program).map_or("not found", |_| "found")
        );
    }
    println!("database: healthy");
    Ok(())
}
async fn auth(command: AuthCommand, paths: &Paths) -> Result<()> {
    let backend = ChatGptBackend::new(paths.config.join("chatgpt-auth.json"))?;
    match command {
        AuthCommand::Status => println!("ChatGPT: {:?}", backend.health().await?),
        AuthCommand::Login { provider } if provider == "chatgpt" => {
            backend.login().await?;
            println!("ChatGPT OAuth login successful");
        }
        AuthCommand::Logout { provider } if provider == "chatgpt" => {
            backend.logout()?;
            println!("ChatGPT OAuth credentials removed");
        }
        _ => bail!("unsupported provider"),
    }
    Ok(())
}

async fn provider_test(provider: &str, config: &Config, paths: &Paths) -> Result<()> {
    let backend: Arc<dyn ChatBackend> = match provider {
        "openai" => Arc::new(OpenAiBackend::new(
            &config.providers.openai.base_url,
            &config.providers.openai.api_key,
        )?),
        "ollama" => Arc::new(OllamaBackend::new(
            &config.providers.ollama.base_url,
            (!config.providers.ollama.api_key.is_empty())
                .then(|| config.providers.ollama.api_key.clone()),
        )?),
        "chatgpt" => Arc::new(ChatGptBackend::new(paths.config.join("chatgpt-auth.json"))?),
        _ => bail!("unsupported provider"),
    };
    println!("health: {:?}", backend.health().await?);
    for model in backend.list_models().await? {
        println!("{}", model.id);
    }
    Ok(())
}
async fn runtime(command: RuntimeCommand) -> Result<()> {
    let manager = LlamaCppManager::new().context("application directories unavailable")?;
    match command {
        RuntimeCommand::Status => println!(
            "{}",
            LlamaCppManager::discover()
                .map_or_else(|| "not installed".into(), |path| path.display().to_string())
        ),
        RuntimeCommand::Install { runtime, yes } => {
            require_runtime(&runtime)?;
            println!("{}", manager.install_plan()?);
            if !yes {
                bail!("not installed: inspect plan, then rerun install with --yes");
            }
            let info = manager.install().await?;
            println!("installed {} at {}", info.version, info.path.display());
        }
        RuntimeCommand::Update { runtime } => {
            require_runtime(&runtime)?;
            if let Some(root) = LlamaCppManager::managed_root().filter(|path| path.exists()) {
                fs::remove_dir_all(root)?;
            }
            let info = manager.install().await?;
            println!("updated {} at {}", info.version, info.path.display());
        }
        RuntimeCommand::Uninstall { runtime, yes } => {
            require_runtime(&runtime)?;
            if !yes {
                bail!("refusing destructive uninstall without --yes");
            }
            if let Some(root) = LlamaCppManager::managed_root().filter(|path| path.exists()) {
                fs::remove_dir_all(root)?;
            }
            println!("uninstalled");
        }
    }
    Ok(())
}
fn require_runtime(name: &str) -> Result<()> {
    if name != "llama-cpp" {
        bail!("unsupported runtime: {name}");
    }
    Ok(())
}
fn model(command: ModelCommand, paths: &Paths) -> Result<()> {
    let registry = paths.data.join("models.txt");
    match command {
        ModelCommand::Add { path } => {
            let path = path.canonicalize()?;
            if path.extension().and_then(|x| x.to_str()) != Some("gguf") || !path.is_file() {
                bail!("expected an existing .gguf file");
            }
            let mut entries = fs::read_to_string(&registry)
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let text = path.display().to_string();
            if !entries.contains(&text) {
                entries.push(text);
            }
            fs::write(registry, entries.join("\n") + "\n")?;
            println!("registered {}", path.display());
        }
        ModelCommand::List => print!("{}", fs::read_to_string(registry).unwrap_or_default()),
    }
    Ok(())
}
fn tool(command: ToolCommand) -> Result<()> {
    match command {
        ToolCommand::List => {
            for (name, tool) in ToolRegistry::standard().iter() {
                println!("{name}\t{}", tool.description());
            }
        }
        ToolCommand::New { name } => scaffold_tool(&name)?,
    }
    Ok(())
}
fn scaffold_tool(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        bail!("tool name must be snake_case");
    }
    let path = PathBuf::from("crates/jxhn-tools/src").join(format!("{name}.rs"));
    if path.exists() {
        bail!("{} exists", path.display());
    }
    fs::write(
        &path,
        format!(
            "//! {name} tool.\n\nuse schemars::JsonSchema;\nuse serde::Deserialize;\n\n#[derive(Deserialize, JsonSchema)]\npub struct Args {{ pub input: String }}\n\n#[cfg(test)]\nmod tests {{ #[test] fn scaffold_compiles() {{ assert!(true); }} }}\n"
        ),
    )?;
    println!(
        "created {}\nregister module and Tool implementation in crates/jxhn-tools/src/lib.rs",
        path.display()
    );
    Ok(())
}
fn find_program(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|path| path.join(name))
            .find(|path| path.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::{BackendError, ModelInfo};

    fn model_ids(models: Result<Vec<ModelInfo>, BackendError>) -> Vec<String> {
        models
            .unwrap_or_default()
            .into_iter()
            .map(|model| model.id)
            .collect()
    }

    #[test]
    fn partial_listing_failure_keeps_available_backends() {
        let ollama_models = model_ids(Ok(vec![ModelInfo {
            id: "llama3".into(),
            display_name: "Llama 3".into(),
            tools: None,
        }]));
        let chatgpt_models = model_ids(Err(BackendError::AuthenticationRequired));
        let backends = vec![ollama_models, chatgpt_models]
            .into_iter()
            .filter(|models| !models.is_empty())
            .collect::<Vec<_>>();

        assert_eq!(backends, vec![vec![String::from("llama3")]]);
    }

    #[test]
    fn all_listing_failures_leave_no_backends() {
        let backends = vec![
            model_ids(Err(BackendError::Unreachable("ollama".into()))),
            model_ids(Err(BackendError::AuthenticationRequired)),
        ]
        .into_iter()
        .filter(|models| !models.is_empty())
        .collect::<Vec<_>>();

        assert!(backends.is_empty());
    }

    #[test]
    fn selects_registered_local_model() {
        let models = vec![PathBuf::from("first.gguf"), PathBuf::from("second.gguf")];

        assert_eq!(
            select_registered_model(&models, "llama-cpp", "second.gguf"),
            Some(&models[1])
        );
        assert_eq!(
            select_registered_model(&models, "ollama", "second.gguf"),
            Some(&models[0])
        );
    }

    #[test]
    fn restores_valid_saved_selection() {
        let config = Config {
            selected_provider: "ollama".into(),
            selected_model: "llama3".into(),
            ..Config::default()
        };
        let chatgpt_models = vec!["gpt-5".into()];
        let ollama_models = vec!["llama3".into()];
        let backends = [
            ("chatgpt", chatgpt_models.as_slice()),
            ("ollama", ollama_models.as_slice()),
        ];

        assert_eq!(
            selected_backend_index(
                &config.selected_provider,
                &config.selected_model,
                backends.into_iter(),
            ),
            1
        );
    }

    #[test]
    fn restores_provider_when_model_is_not_selected_yet() {
        let chatgpt_models = vec!["gpt-5".into()];
        let ollama_models = vec!["llama3".into()];
        let backends = [
            ("chatgpt", chatgpt_models.as_slice()),
            ("ollama", ollama_models.as_slice()),
        ];
        assert_eq!(
            selected_backend_index("ollama", "", backends.into_iter()),
            1
        );
    }

    #[test]
    fn invalid_saved_selection_falls_back_to_first_backend() {
        let config = Config {
            selected_provider: "ollama".into(),
            selected_model: "nonexistent".into(),
            ..Config::default()
        };
        let chatgpt_models = vec!["gpt-5".into()];
        let ollama_models = vec!["llama3".into()];
        let backends = [
            ("chatgpt", chatgpt_models.as_slice()),
            ("ollama", ollama_models.as_slice()),
        ];

        assert_eq!(
            selected_backend_index(
                &config.selected_provider,
                &config.selected_model,
                backends.into_iter(),
            ),
            0
        );
    }
}
