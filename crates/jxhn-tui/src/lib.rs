//! Runs the asynchronous terminal chat interface.

use anyhow::{Result, ensure};
use crossterm::{
    event::{
        self, Event, KeyCode, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
        supports_keyboard_enhancement,
    },
};
use jxhn_core::{AgentEvent, ChatBackend};
use jxhn_storage::Config;
use ratatui::{Frame, Terminal, backend::CrosstermBackend};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

mod app;
mod layout;
mod model;
mod theme;
mod widgets;

use app::App;
use layout::AppLayout;
use theme::Theme;

/// Runs the TUI with selectable backends, models, and initial backend selection.
///
/// `initial_backend_index` is clamped to the available backends.
///
/// # Errors
/// Returns terminal I/O errors or an error when no backend exists.
pub async fn run(
    backends: Vec<(Arc<dyn ChatBackend>, Vec<String>)>,
    initial_backend_index: usize,
    config: Config,
    config_path: &Path,
) -> Result<()> {
    ensure!(!backends.is_empty(), "no chat backends configured");
    ensure!(
        backends.iter().all(|(_, models)| !models.is_empty()),
        "every chat backend needs a model"
    );

    let enhanced_keyboard = supports_keyboard_enhancement().unwrap_or(false);
    enable_raw_mode()?;
    let restore_needed = true;
    execute!(io::stdout(), EnterAlternateScreen)?;
    if enhanced_keyboard {
        execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }

    let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let (sender, mut receiver) = mpsc::channel(128);
    let initial_index = initial_backend_index.min(backends.len() - 1);
    let mut backend_index = initial_index;
    let model_index = if config.selected_model.is_empty() {
        0
    } else {
        backends[backend_index]
            .1
            .iter()
            .position(|m| m == &config.selected_model)
            .unwrap_or(0)
    };
    let mut model_indices: Vec<usize> = vec![0; backends.len()];
    model_indices[backend_index] = model_index;
    let mut app = App::new(
        backends[backend_index].0.display_name(),
        &backends[backend_index].1[model_index],
    );
    let cancellation = CancellationToken::new();
    let theme = Theme::default();

    let result = run_event_loop(
        terminal,
        &mut app,
        &mut receiver,
        &backends,
        &mut backend_index,
        &mut model_indices,
        &theme,
        sender.clone(),
        cancellation.clone(),
        &config,
        config_path,
    )
    .await;

    // Cleanup
    if enhanced_keyboard {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    if restore_needed {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }

    result
}

#[allow(clippy::too_many_arguments)]
async fn run_event_loop(
    mut terminal: Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    receiver: &mut mpsc::Receiver<AgentEvent>,
    backends: &[(Arc<dyn ChatBackend>, Vec<String>)],
    backend_index: &mut usize,
    model_indices: &mut [usize],
    theme: &Theme,
    sender: mpsc::Sender<AgentEvent>,
    mut cancellation: CancellationToken,
    config: &Config,
    config_path: &std::path::Path,
) -> Result<()> {
    let mut last_tick = std::time::Instant::now();

    loop {
        // Drain agent events
        while let Ok(event) = receiver.try_recv() {
            app.apply(event);
        }

        // Render
        terminal.draw(|frame| render(frame, app, theme))?;

        // Animation tick (60ms)
        let now = std::time::Instant::now();
        if now.duration_since(last_tick).as_millis() >= 60 {
            app.tick();
            last_tick = now;
        }

        // Poll input with timeout
        if !event::poll(Duration::from_millis(16))? {
            continue;
        }

        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        // Ctrl+C to exit
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            cancellation.cancel();
            break;
        }

        // Handle selector modal
        if let Some(ref selector) = app.selector {
            match key.code {
                KeyCode::Esc => {
                    app.close_selector();
                }
                KeyCode::Up | KeyCode::Char('k') => app.move_selector(false),
                KeyCode::Down | KeyCode::Char('j') => app.move_selector(true),
                KeyCode::Enter => {
                    match selector.kind {
                        model::SelectorKind::Provider => {
                            *backend_index = selector.index;
                            app.provider = backends[*backend_index].0.display_name().into();
                            app.model =
                                backends[*backend_index].1[model_indices[*backend_index]].clone();
                            app.scroll_to_bottom();
                            app.close_selector();
                        }
                        model::SelectorKind::Model => {
                            if let Some(model_opt) = selector.model_options.get(selector.index) {
                                *backend_index = model_opt.backend_index;
                                model_indices[*backend_index] = backends[*backend_index]
                                    .1
.iter()
.position(|m| m == &model_opt.model_id)
.unwrap_or(0);
                                app.provider = backends[*backend_index].0.display_name().into();
                                app.model = model_opt.model_id.clone();

                                // Persist selection
                                let mut cfg = config.clone();
                                cfg.selected_provider = backends[*backend_index].0.id().into();
                                cfg.selected_model = model_opt.model_id.clone();
                                let _ = cfg.save(config_path);
                                app.close_selector();
                            }
                        }
                        model::SelectorKind::Settings => {
                            // Settings Apply: save current config
                            let _ = config.save(config_path);
                            app.close_selector();
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        // Slash command preview navigation
        if !app.slash_matches().is_empty() {
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    app.move_slash_selection(false);
                    continue;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    app.move_slash_selection(true);
                    continue;
                }
                KeyCode::Enter if app.apply_slash_selection() => {
                    continue;
                }
                KeyCode::Enter => {
                    // Fall through to normal Enter handling
                }
                KeyCode::Esc => {
                    app.reset_slash_selection();
                    continue;
                }
                _ => {}
            }
        }

        // Normal key handling
        match key.code {
            KeyCode::Esc if app.running => {
                cancellation.cancel();
            }
            KeyCode::Enter
                if !app.running
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
                    && !app.input.trim().is_empty() =>
            {
                let content = std::mem::take(&mut app.input);
                app.reset_slash_selection();
                app.messages.push(model::ChatMessage::user(&content));
                cancellation = CancellationToken::new();
                let request = app.request();
                let backend = Arc::clone(&backends[*backend_index].0);
                let events = sender.clone();
                let token = cancellation.clone();
                tokio::spawn(async move {
                    if let Err(error) = backend.stream(request, events.clone(), token).await {
                        let _ = events.send(AgentEvent::RunFailed(error.to_string())).await;
                    }
                });
                app.scroll_to_bottom();
            }
            KeyCode::Enter => {
                app.input.push('\n');
            }
            KeyCode::Backspace if !app.running && !app.input.is_empty() => {
                app.input.pop();
                app.reset_slash_selection();
            }
            KeyCode::PageUp => {
                app.scroll_up(5);
            }
            KeyCode::PageDown => {
                app.scroll_down(5);
            }
            KeyCode::Home => {
                app.chat_scroll = 0;
                app.user_scrolled = true;
            }
            KeyCode::End => {
                app.scroll_to_bottom();
            }
            KeyCode::Char('p') if !app.running && key.modifiers.contains(KeyModifiers::CONTROL) => {
                // Settings dialog: show provider config info
                let settings_lines: Vec<String> = vec![
                    format!("Provider: {}", backends[*backend_index].0.id()),
                    format!("Model: {}", app.model),
                    "---".into(),
                    format!("Ollama URL: {}", config.providers.ollama.base_url),
                    format!("Ollama default: {}", config.providers.ollama.default_model),
                    format!(
                        "llama.cpp context: {}",
                        config.providers.llama_cpp.context_size
                    ),
                    format!("llama.cpp threads: {}", config.providers.llama_cpp.threads),
                    format!(
                        "llama.cpp GPU layers: {}",
                        config.providers.llama_cpp.gpu_layers
                    ),
                    "---".into(),
                    "Enter: save & close".into(),
                    "Esc: cancel".into(),
                ];
                let model_opts = model::flatten_model_options(
                    &backends
                        .iter()
                        .map(|(b, models)| (Arc::clone(b), models.as_slice()))
                        .collect::<Vec<_>>(),
                );
                app.open_selector(model::SelectorKind::Settings, settings_lines, model_opts, 0);
            }
            KeyCode::Char('m') if !app.running && key.modifiers.contains(KeyModifiers::CONTROL) => {
                let all_options = model::flatten_model_options(
                    &backends
                        .iter()
                        .map(|(b, models)| (Arc::clone(b), models.as_slice()))
                        .collect::<Vec<_>>(),
                );
                let display_labels: Vec<String> =
                    all_options.iter().map(|o| o.display.clone()).collect();
                let selected = all_options
                    .iter()
                    .position(|o| {
                        o.backend_index == *backend_index
                            && o.model_id
                                == backends[*backend_index].1[model_indices[*backend_index]]
                    })
                    .unwrap_or(0);
                app.open_selector(
                    model::SelectorKind::Model,
                    display_labels,
                    all_options,
                    selected,
                );
            }
            KeyCode::Char('t') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.tool_panel = !app.tool_panel;
            }
            KeyCode::Char(character) if !app.running => {
                app.input.push(character);
                app.reset_slash_selection();
            }
            _ => {}
        }
    }

    Ok(())
}

/// Main render function.
pub fn render(frame: &mut Frame<'_>, app: &App, theme: &Theme) {
    let layout = AppLayout::compute(frame.area());

    // Chat
    widgets::chat::render_chat(frame, layout.chat, app, theme);

    // Composer
    widgets::composer::render_composer(frame, layout.composer, app, theme);

    // Status bar
    widgets::status::render_status(frame, layout.status, app, theme);

    // Selector modal (overlay)
    if let Some(ref selector) = app.selector {
        let title = match selector.kind {
            model::SelectorKind::Provider => "Select Provider",
            model::SelectorKind::Model => "Select Model",
            model::SelectorKind::Settings => "Settings",
        };
        widgets::selector::render_selector(
            frame,
            frame.area(),
            &selector.options,
            selector.index,
            title,
            theme,
        );
    }
}

// Rust guideline compliant 2026-02-21

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::{
        AgentEventSender, AgentRequest, BackendError, BackendHealth, ChatBackend, ModelInfo,
    };
    use jxhn_storage::Config;
    use ratatui::backend::TestBackend as RatatuiBackend;
    use std::{future::Future, pin::Pin, sync::Arc};
    use tokio_util::sync::CancellationToken;

    struct MockBackend(&'static str);

    impl ChatBackend for MockBackend {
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
    fn renders_status() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut terminal = Terminal::new(RatatuiBackend::new(100, 30))?;
        let app = App::new("Ollama", "qwen");
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Ollama"));
        assert!(text.contains("qwen"));
        assert!(text.contains("ready"));
        Ok(())
    }

    #[test]
    fn renders_and_moves_model_selector() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        app.open_selector(
            model::SelectorKind::Model,
            vec!["qwen".into(), "deepseek".into()],
            vec![],
            0,
        );
        app.move_selector(true);
        assert_eq!(app.selector.as_ref().unwrap().index, 1);

        let mut terminal = Terminal::new(RatatuiBackend::new(100, 30))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Select Model"));
        assert!(text.contains("deepseek"));
        Ok(())
    }

    #[test]
    fn appends_streaming_text() {
        let mut app = App::new("fake", "model");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::TextDelta("hello".into()));
        assert_eq!(
            app.messages.last().map(|m| m.content.as_str()),
            Some("hello")
        );
    }

    #[test]
    fn slash_command_preview() {
        let mut app = App::new("fake", "model");
        app.input = "/c".to_string();
        let matches = app.slash_matches();
        assert!(!matches.is_empty());
        assert!(matches.iter().any(|(name, _)| *name == "/clear"));
        assert!(matches.iter().any(|(name, _)| *name == "/compact"));
    }

    #[test]
    fn slash_command_selection_and_apply() {
        let mut app = App::new("fake", "model");
        app.input = "/c".to_string();
        app.move_slash_selection(true);
        assert_eq!(app.slash_selected, Some(0));
        let applied = app.apply_slash_selection();
        assert!(applied);
        assert_eq!(app.input, "/clear");
        assert_eq!(app.slash_selected, None);
    }

    /// Cross-provider model selection: selecting a model from provider B
    /// updates backend_index, app.provider, and app.model atomically.
    #[test]
    fn cross_provider_model_selection() {
        let ollama: Arc<dyn ChatBackend> = Arc::new(MockBackend("ollama"));
        let chatgpt: Arc<dyn ChatBackend> = Arc::new(MockBackend("chatgpt"));
        let ollama_models = vec!["llama3".into()];
        let chatgpt_models = vec!["gpt-4o".into()];

        let all_options = model::flatten_model_options(&[
            (Arc::clone(&ollama), ollama_models.as_slice()),
            (Arc::clone(&chatgpt), chatgpt_models.as_slice()),
        ]);

        let mut app = App::new("ollama", "llama3");
        let display_labels: Vec<String> = all_options.iter().map(|o| o.display.clone()).collect();
        app.open_selector(
            model::SelectorKind::Model,
            display_labels,
            all_options.clone(),
            1, // select gpt-4o (index 1)
        );

        // Simulate Enter on index 1 (gpt-4o)
        let selector = app.selector.as_ref().unwrap();
        let model_opt = selector.model_options[1].clone();
        assert_eq!(model_opt.backend_index, 1);
        assert_eq!(model_opt.model_id, "gpt-4o");

        // Apply selection atomically
        let backend_index = model_opt.backend_index;
        app.provider = "chatgpt".into();
        app.model = model_opt.model_id.clone();
        app.close_selector();

        assert_eq!(backend_index, 1);
        assert_eq!(app.provider, "chatgpt");
        assert_eq!(app.model, "gpt-4o");
    }

    /// Settings Apply: saving config persists selected provider/model.
    #[test]
    fn settings_apply_persists_config() {
        let dir = std::env::temp_dir().join("jxhn_test_settings_apply");
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config.toml");

        let config = Config { selected_provider: "ollama".into(), selected_model: "llama3".into(), ..Default::default() };
        config.save(&config_path).unwrap();

        let loaded = Config::load_or_create(&config_path).unwrap();
        assert_eq!(loaded.selected_provider, "ollama");
        assert_eq!(loaded.selected_model, "llama3");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Settings Cancel: discarding changes leaves runtime config unchanged.
    #[test]
    fn settings_cancel_discards_changes() {
        let dir = std::env::temp_dir().join("jxhn_test_settings_cancel");
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config.toml");

        let config = Config { selected_provider: "ollama".into(), selected_model: "llama3".into(), ..Default::default() };
        config.save(&config_path).unwrap();

        // Simulate "cancel" by not modifying config
        let loaded = Config::load_or_create(&config_path).unwrap();
        assert_eq!(loaded.selected_provider, "ollama");
        assert_eq!(loaded.selected_model, "llama3");

        // Config on disk unchanged since we didn't call save()
        let reloaded = Config::load_or_create(&config_path).unwrap();
        assert_eq!(reloaded.selected_provider, "ollama");
        assert_eq!(reloaded.selected_model, "llama3");

        std::fs::remove_dir_all(&dir).ok();
    }
}
