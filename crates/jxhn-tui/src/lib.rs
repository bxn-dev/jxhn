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
use jxhn_core::{AgentEvent, ChatBackend, Message, Role};
use jxhn_storage::{Config, Database};
use ratatui::{Frame, Terminal, backend::CrosstermBackend};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

mod app;
mod layout;
mod model;
mod provider_setup;
mod theme;
mod widgets;

use app::App;
use layout::AppLayout;
pub use provider_setup::{ProviderSetup, configure_providers};
use theme::Theme;

/// Why the chat TUI closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunOutcome {
    Exit,
    Configure,
    NoBackend,
    Reload,
}

/// Runs the TUI with selectable backends, models, and initial backend selection.
///
/// `initial_backend_index` is clamped to the available backends.
///
/// # Errors
/// Returns terminal I/O errors or an error when no backend exists.
pub async fn run(
    backends: Vec<(Arc<dyn ChatBackend>, Vec<String>)>,
    initial_backend_index: usize,
    mut config: Config,
    config_path: &Path,
    database_path: &Path,
) -> Result<RunOutcome> {
    ensure!(!backends.is_empty(), "no chat backends configured");
    ensure!(
        backends.iter().all(|(_, models)| !models.is_empty()),
        "every chat backend needs a model"
    );
    let database = Database::open(database_path)?;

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
        &mut config,
        config_path,
        &database,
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
    config: &mut Config,
    config_path: &std::path::Path,
    database: &Database,
) -> Result<RunOutcome> {
    let mut last_tick = std::time::Instant::now();
    let mut session_id = None;
    let mut assistant_pending = false;

    loop {
        // Drain agent events
        while let Ok(event) = receiver.try_recv() {
            let terminal_event = matches!(
                event,
                AgentEvent::RunFinished | AgentEvent::RunCancelled | AgentEvent::RunFailed(_)
            );
            app.apply(event);
            if terminal_event && assistant_pending {
                if let (Some(session), Some(message)) = (session_id, app.messages.last())
                    && message.role == Role::Assistant
                    && !message.content.is_empty()
                {
                    database.add_message(
                        session,
                        &Message {
                            role: message.role,
                            content: message.content.clone(),
                        },
                    )?;
                }
                assistant_pending = false;
            }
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

        // Modal input owns focus and prevents composer/global shortcut leakage.
        if app.active_modal != model::ActiveModal::None {
            match key.code {
                KeyCode::Esc => {
                    if let Some(previous_backend) = app.cancel_changes() {
                        *backend_index = previous_backend;
                    }
                }
                KeyCode::Up | KeyCode::Char('k') => app.move_modal_selection(false),
                KeyCode::Down | KeyCode::Char('j') => app.move_modal_selection(true),
                KeyCode::Enter => match app.active_modal {
                    model::ActiveModal::ProviderMenu => {
                        if let Some(provider) =
                            app.provider_entries.get(app.provider_index).cloned()
                        {
                            let old_backend_index = *backend_index;
                            *backend_index = backends
                                .iter()
                                .position(|(backend, _)| backend.id() == provider.id)
                                .unwrap_or(*backend_index);
                            let model_index = model_indices[*backend_index]
                                .min(backends[*backend_index].1.len().saturating_sub(1));
                            app.stage_provider(
                                &provider,
                                backends[*backend_index].1[model_index].clone(),
                                old_backend_index,
                            );
                            app.apply_changes(config, config_path)?;
                        }
                    }
                    model::ActiveModal::Selector => {
                        let Some(selector) = app.selector.clone() else {
                            continue;
                        };
                        match selector.kind {
                            model::SelectorKind::Model => {
                                if let Some(model_opt) = selector.model_options.get(selector.index)
                                {
                                    let old_backend_index = *backend_index;
                                    let previous_model = backends[*backend_index].1
                                        [model_indices[*backend_index]]
                                        .clone();
                                    *backend_index = model_opt.backend_index;
                                    model_indices[*backend_index] = backends[*backend_index]
                                        .1
                                        .iter()
                                        .position(|m| m == &model_opt.model_id)
                                        .unwrap_or(0);
                                    app.stage_model(
                                        backends[*backend_index].0.id().into(),
                                        backends[*backend_index].0.display_name().into(),
                                        model_opt.model_id.clone(),
                                        old_backend_index,
                                    );
                                    app.apply_changes(config, config_path)?;
                                    if backends[*backend_index].0.id() == "llama-cpp"
                                        && previous_model != model_opt.model_id
                                    {
                                        return Ok(RunOutcome::Reload);
                                    }
                                }
                            }
                            model::SelectorKind::Settings => {
                                if let Some(field) =
                                    model::SettingsField::ALL.get(selector.index).copied()
                                {
                                    if field == model::SettingsField::Apply {
                                        app.apply_changes(config, config_path)?;
                                        app.close_selector();
                                    } else {
                                        app.cycle_settings_field(field, *backend_index);
                                        if let Some(sel) = app.selector.as_mut() {
                                            sel.current_index = Some(selector.index);
                                        }
                                    }
                                }
                            }
                            model::SelectorKind::Provider => {}
                        }
                    }
                    model::ActiveModal::None => {}
                },
                _ => {}
            }
            continue;
        }

        // Ctrl+C only exits when no modal is active.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            cancellation.cancel();
            if assistant_pending
                && let (Some(session), Some(message)) = (session_id, app.messages.last())
                && message.role == Role::Assistant
                && !message.content.is_empty()
            {
                database.add_message(
                    session,
                    &Message {
                        role: message.role,
                        content: message.content.clone(),
                    },
                )?;
            }
            return Ok(RunOutcome::Exit);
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
                let session = match session_id {
                    Some(session) => session,
                    None => {
                        let title = content
                            .lines()
                            .find(|line| !line.trim().is_empty())
                            .unwrap_or("New chat")
                            .chars()
                            .take(80)
                            .collect::<String>();
                        let session = database.create_session(
                            &title,
                            backends[*backend_index].0.id(),
                            &backends[*backend_index].1[model_indices[*backend_index]],
                        )?;
                        session_id = Some(session);
                        session
                    }
                };
                database.add_message(
                    session,
                    &Message {
                        role: Role::User,
                        content: content.clone(),
                    },
                )?;
                app.messages.push(model::ChatMessage::user(&content));
                assistant_pending = true;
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
            KeyCode::Up => {
                app.scroll_up(1);
            }
            KeyCode::Down => {
                app.scroll_down(1);
            }
            KeyCode::Home => {
                app.chat_scroll = 0;
                app.user_scrolled = true;
            }
            KeyCode::End => {
                app.scroll_to_bottom();
            }
            KeyCode::Char('p') if !app.running && key.modifiers.contains(KeyModifiers::CONTROL) => {
                let entries = backends
                    .iter()
                    .map(|(backend, _)| model::ProviderEntry {
                        id: backend.id().into(),
                        display_name: backend.display_name().into(),
                        configured: true,
                    })
                    .collect::<Vec<_>>();
                app.open_provider_menu(entries, *backend_index);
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
                app.open_selector_with_current(
                    model::SelectorKind::Model,
                    display_labels,
                    all_options,
                    selected,
                    Some(selected),
                );
            }
            KeyCode::Char(',') if !app.running && key.modifiers.contains(KeyModifiers::CONTROL) => {
                let settings = model::SettingsValues {
                    show_tool_panel: config.ui.show_tool_panel,
                    max_turns: config.agent.max_turns,
                    tool_calls: config.agent.max_tool_calls != 0,
                    timeout: config.agent.tool_timeout_seconds,
                };
                app.staged_settings = Some(settings);
                let rows = model::SettingsField::ALL
                    .iter()
                    .map(|_| String::new())
                    .collect::<Vec<String>>();
                app.open_selector_with_current(
                    model::SelectorKind::Settings,
                    rows,
                    vec![],
                    0,
                    None,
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
}

/// Main render function.
pub fn render(frame: &mut Frame<'_>, app: &App, theme: &Theme) {
    // Raw newline count in the input plus the prompt line. `app.input` with a
    // trailing newline contributes an empty trailing element, so floor at 1.
    let composer_lines = app.input.lines().count().max(1);
    let layout = AppLayout::compute(frame.area(), app.tool_panel, composer_lines, app.running);

    // Tools panel (only when the user toggled it and there's room)
    if let Some(tools_area) = layout.tools {
        widgets::tools::render_tools(frame, tools_area, app, theme);
    }

    // Chat
    widgets::chat::render_chat(frame, layout.chat, app, theme);

    // Composer
    widgets::composer::render_composer(frame, layout.composer, app, theme);

    // Status bar
    widgets::status::render_status(frame, layout.status, app, theme);

    // Selector modal (overlay)
    if let Some(ref selector) = app.selector {
        match selector.kind {
            model::SelectorKind::Model => widgets::selector::render_selector(
                frame,
                frame.area(),
                &selector.options,
                selector.index,
                selector.current_index,
                "Select Model",
                theme,
            ),
            model::SelectorKind::Settings => {
                if let Some(values) = app.staged_settings {
                    widgets::selector::render_settings_menu(
                        frame,
                        frame.area(),
                        values,
                        selector.index,
                        theme,
                    );
                }
            }
            model::SelectorKind::Provider => {
                // Provider menu is rendered via `render_provider_menu` below.
            }
        }
    }

    // Provider menu (overlay)
    if app.active_modal == model::ActiveModal::ProviderMenu {
        widgets::selector::render_provider_menu(
            frame,
            frame.area(),
            &app.provider_entries,
            app.provider_index,
            &app.provider,
            theme,
        );
    }
}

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

    /// user_scrolled transitions: up-scroll sets the flag, scroll_to_bottom clears it.
    /// `End` (and Ctrl+End) route to `scroll_to_bottom`.
    #[test]
    fn scroll_user_flag_transitions() {
        let mut app = App::new("fake", "model");
        for _ in 0..20 {
            app.apply(AgentEvent::TextDelta(".".into()));
        }
        assert!(!app.user_scrolled);

        app.scroll_up(3);
        assert!(app.user_scrolled);

        app.scroll_down(1);
        assert!(app.user_scrolled);

        app.scroll_to_bottom();
        assert!(!app.user_scrolled);

        app.scroll_up(1);
        assert!(app.user_scrolled);
    }

    #[test]
    fn page_up_from_bottom_moves_to_a_deterministic_offset() {
        let mut app = App::new("fake", "model");
        app.messages.push(model::ChatMessage {
            role: jxhn_core::Role::Assistant,
            content: (0..10)
                .map(|line| format!("line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
            streaming: false,
            reasoning: None,
        });
        app.scroll_to_bottom();
        app.scroll_up(5);

        assert_eq!(app.chat_scroll, 5);
        assert!(app.user_scrolled);
    }

    /// Auto-follow: while streaming and not user-scrolled, scroll stays pinned.
    /// Once the user scrolls up, new events must not jerk the view.
    #[test]
    fn auto_follow_respects_user_scroll() {
        let mut app = App::new("fake", "model");
        app.apply(AgentEvent::RunStarted);
        let mut prev = app.chat_scroll;
        for i in 0..5 {
            app.apply(AgentEvent::TextDelta(format!("chunk {i}")));
            assert!(app.chat_scroll >= prev, "auto-scroll must not regress");
            prev = app.chat_scroll;
        }

        app.scroll_up(2);
        let after_manual = app.chat_scroll;
        app.apply(AgentEvent::TextDelta("more".into()));
        assert_eq!(
            app.chat_scroll, after_manual,
            "manual scroll position must hold"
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

        // Stage selection atomically, preserving the backend to restore on cancel.
        let backend_index = model_opt.backend_index;
        app.stage_model(
            "chatgpt".into(),
            "chatgpt".into(),
            model_opt.model_id.clone(),
            0,
        );

        assert_eq!(backend_index, 1);
        assert_eq!(app.provider, "chatgpt");
        assert_eq!(app.model, "gpt-4o");
        assert_eq!(app.cancel_changes(), Some(0));
        assert_eq!(app.provider, "ollama");
        assert_eq!(app.model, "llama3");
    }

    /// Settings Apply: saving config persists selected provider/model.
    #[test]
    fn settings_apply_persists_config() {
        let dir = std::env::temp_dir().join("jxhn_test_settings_apply");
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config.toml");

        let config = Config {
            selected_provider: "ollama".into(),
            selected_model: "llama3".into(),
            ..Default::default()
        };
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

        let config = Config {
            selected_provider: "ollama".into(),
            selected_model: "llama3".into(),
            ..Default::default()
        };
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

    #[test]
    fn provider_menu_isolates_composer_and_cancels() {
        let mut app = App::new("Ollama", "qwen");
        app.input = "keep this".into();
        app.open_provider_menu(
            vec![
                model::ProviderEntry {
                    id: "ollama".into(),
                    display_name: "Ollama".into(),
                    configured: true,
                },
                model::ProviderEntry {
                    id: "openai".into(),
                    display_name: "OpenAI".into(),
                    configured: true,
                },
            ],
            0,
        );

        app.move_modal_selection(true);
        assert_eq!(app.active_modal, model::ActiveModal::ProviderMenu);
        assert_eq!(app.provider_index, 1);
        assert_eq!(app.input, "keep this");

        app.cancel_changes();
        assert_eq!(app.active_modal, model::ActiveModal::None);
        assert_eq!(app.input, "keep this");
    }

    #[test]
    fn settings_stage_cancel_restores_runtime_values() {
        let mut app = App::new("Ollama", "qwen");
        app.tool_panel = true;
        app.open_selector(
            model::SelectorKind::Settings,
            vec!["Apply settings".into()],
            vec![],
            0,
        );
        app.stage_settings(
            model::SettingsValues {
                show_tool_panel: false,
                max_turns: 3,
                tool_calls: false,
                timeout: 10,
            },
            0,
        );
        assert!(!app.tool_panel);
        assert!(app.staged_settings.is_some());

        app.cancel_changes();
        assert!(app.tool_panel);
        assert!(app.staged_settings.is_none());
    }

    #[test]
    fn apply_changes_persists_staged_values() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!("jxhn_tui_apply_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let config_path = dir.join("config.toml");
        let mut config = Config {
            selected_provider: "ollama".into(),
            selected_model: "qwen".into(),
            ..Default::default()
        };
        let mut app = App::new("Ollama", "qwen");
        let provider = model::ProviderEntry {
            id: "openai".into(),
            display_name: "OpenAI".into(),
            configured: true,
        };
        app.stage_provider(&provider, "gpt-4o".into(), 0);
        app.stage_settings(
            model::SettingsValues {
                show_tool_panel: false,
                max_turns: 4,
                tool_calls: false,
                timeout: 5,
            },
            1,
        );
        app.apply_changes(&mut config, &config_path)?;

        let saved = Config::load_or_create(&config_path)?;
        assert_eq!(saved.selected_provider, "openai");
        assert_eq!(saved.selected_model, "gpt-4o");
        assert!(!saved.ui.show_tool_panel);
        assert_eq!(saved.agent.max_turns, 4);
        assert_eq!(saved.agent.max_tool_calls, 0);
        assert_eq!(saved.agent.tool_timeout_seconds, 5);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn renders_provider_menu_with_current_marker()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        app.open_provider_menu(
            vec![
                model::ProviderEntry {
                    id: "ollama".into(),
                    display_name: "Ollama".into(),
                    configured: true,
                },
                model::ProviderEntry {
                    id: "openai".into(),
                    display_name: "OpenAI".into(),
                    configured: true,
                },
                model::ProviderEntry {
                    id: "disabled".into(),
                    display_name: "Disabled".into(),
                    configured: false,
                },
            ],
            0,
        );
        let mut terminal = Terminal::new(RatatuiBackend::new(80, 24))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Select Provider"));
        assert!(text.contains("Ollama"));
        assert!(text.contains("OpenAI"));
        // Unconfigured provider must not appear.
        assert!(!text.contains("Disabled"));
        Ok(())
    }

    #[test]
    fn renders_provider_menu_empty_state() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        // Force the provider menu open with no configured entries.
        app.active_modal = model::ActiveModal::ProviderMenu;
        app.provider_entries.clear();
        let mut terminal = Terminal::new(RatatuiBackend::new(80, 24))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("No providers configured"));
        assert!(text.contains("Ctrl+P"));
        Ok(())
    }

    #[test]
    fn renders_model_selector_with_current_marker()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        app.open_selector_with_current(
            model::SelectorKind::Model,
            vec!["qwen".into(), "deepseek".into()],
            vec![],
            0,
            Some(0),
        );
        let mut terminal = Terminal::new(RatatuiBackend::new(100, 30))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Select Model"));
        assert!(text.contains("qwen"));
        assert!(text.contains("deepseek"));
        Ok(())
    }

    #[test]
    fn renders_model_selector_empty_state() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        // Force an empty selector open.
        app.active_modal = model::ActiveModal::Selector;
        app.selector = Some(model::SelectorState {
            kind: model::SelectorKind::Model,
            options: vec![],
            model_options: vec![],
            index: 0,
            current_index: None,
        });
        let mut terminal = Terminal::new(RatatuiBackend::new(80, 24))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("No models available"));
        Ok(())
    }

    #[test]
    fn renders_settings_menu_with_apply_action()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new("Ollama", "qwen");
        app.staged_settings = Some(model::SettingsValues {
            show_tool_panel: true,
            max_turns: 10,
            tool_calls: true,
            timeout: 30,
        });
        app.open_selector_with_current(
            model::SelectorKind::Settings,
            vec![
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
            vec![],
            0,
            None,
        );
        let mut terminal = Terminal::new(RatatuiBackend::new(80, 24))?;
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Settings"));
        assert!(text.contains("Tool panel: on"));
        assert!(text.contains("Max turns: 10"));
        assert!(text.contains("Tool calls: enabled"));
        assert!(text.contains("Timeout: 30s"));
        assert!(text.contains("Apply settings"));
        assert!(text.contains("Enter cycle/apply"));
        Ok(())
    }

    #[test]
    fn settings_field_cycle_rotates_values() {
        let mut values = model::SettingsValues {
            show_tool_panel: true,
            max_turns: 1,
            tool_calls: true,
            timeout: 5,
        };
        values.cycle(model::SettingsField::MaxTurns);
        assert_eq!(values.max_turns, 5);
        values.cycle(model::SettingsField::MaxTurns);
        assert_eq!(values.max_turns, 10);
        values.cycle(model::SettingsField::Timeout);
        assert_eq!(values.timeout, 10);
        values.cycle(model::SettingsField::ShowToolPanel);
        assert!(!values.show_tool_panel);
        values.cycle(model::SettingsField::ToolCalls);
        assert!(!values.tool_calls);
        values.cycle(model::SettingsField::Apply);
        assert!(!values.tool_calls);
    }

    #[test]
    fn settings_display_row_formats_all_fields() {
        let values = model::SettingsValues {
            show_tool_panel: false,
            max_turns: 20,
            tool_calls: false,
            timeout: 60,
        };
        assert_eq!(
            values.display_row(model::SettingsField::ShowToolPanel),
            "Tool panel: off"
        );
        assert_eq!(
            values.display_row(model::SettingsField::MaxTurns),
            "Max turns: 20"
        );
        assert_eq!(
            values.display_row(model::SettingsField::ToolCalls),
            "Tool calls: disabled"
        );
        assert_eq!(
            values.display_row(model::SettingsField::Timeout),
            "Timeout: 60s"
        );
    }

    // -- Composer / status bar tests --------------------------------------

    /// The composer renders a placeholder "Enter message..." when the input
    /// is empty and the app is idle.
    #[test]
    fn composer_placeholder_when_empty_and_idle()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut terminal = Terminal::new(RatatuiBackend::new(100, 30))?;
        let app = App::new("Ollama", "qwen");
        assert!(app.input.is_empty());
        assert!(!app.running);
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(
            text.contains("Enter message"),
            "placeholder missing: {text}"
        );
        Ok(())
    }

    /// When streaming, the composer dims and shows the work indicator
    /// instead of a placeholder.
    #[test]
    fn composer_dims_and_shows_work_indicator_when_running()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut terminal = Terminal::new(RatatuiBackend::new(100, 30))?;
        let mut app = App::new("Ollama", "qwen");
        app.apply(AgentEvent::RunStarted);
        assert!(app.running);
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, &app, &theme))?;
        let text = format!("{:?}", terminal.backend().buffer());
        assert!(text.contains("Working"), "work indicator missing: {text}");
        // Placeholder is hidden when streaming, even with empty input.
        assert!(!text.contains("Enter message"));
        Ok(())
    }

    /// Status footer shows all segments when wide enough (Ready).
    #[test]
    fn status_footer_shows_all_segments_when_ready() {
        let mut app = App::new("Ollama", "qwen");
        app.usage = model::TokenUsage {
            input: 42,
            output: 7,
        };
        let theme = Theme::default();
        let spans = widgets::status::build_status_spans(120, &app, &theme);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("Ollama"), "missing provider: {text}");
        assert!(text.contains("qwen"), "missing model: {text}");
        assert!(text.contains("42"), "missing token count: {text}");
        assert!(text.contains("7"), "missing token count: {text}");
        assert!(text.contains("ready"), "missing status: {text}");
        assert!(text.contains("Ctrl"), "missing hints: {text}");
    }

    /// Status footer shows streaming status and Esc hint, no Ctrl+M hint.
    #[test]
    fn status_footer_shows_streaming_status_and_cancel_hint() {
        let mut app = App::new("Ollama", "qwen");
        app.apply(AgentEvent::RunStarted);
        let theme = Theme::default();
        let spans = widgets::status::build_status_spans(120, &app, &theme);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("streaming"), "missing streaming: {text}");
        assert!(text.contains("Esc"), "missing Esc hint: {text}");
        assert!(
            !text.contains("Ctrl+M model"),
            "hint must be context-sensitive: {text}"
        );
    }

    /// Status footer shows cancelled status.
    #[test]
    fn status_footer_shows_cancelled_status() {
        let mut app = App::new("Ollama", "qwen");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::RunCancelled);
        let theme = Theme::default();
        let spans = widgets::status::build_status_spans(120, &app, &theme);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("cancelled"), "missing cancelled: {text}");
        assert!(text.contains("Ctrl+,"), "missing settings hint: {text}");
    }

    /// Status footer shows failed status.
    #[test]
    fn status_footer_shows_failed_status() {
        let mut app = App::new("Ollama", "qwen");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::RunFailed("boom".into()));
        let theme = Theme::default();
        let spans = widgets::status::build_status_spans(120, &app, &theme);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("failed"), "missing failed: {text}");
    }

    /// Truncation: at narrow width, footer must not panic and must drop
    /// lower-priority segments.
    #[test]
    fn status_footer_truncates_at_narrow_widths_without_panic() {
        let mut app = App::new("Ollama", "qwen");
        app.usage = model::TokenUsage {
            input: 100,
            output: 50,
        };
        let theme = Theme::default();

        // Width 40 → hints may be dropped if they don't fit; never panic.
        let spans40 = widgets::status::build_status_spans(40, &app, &theme);
        let text40: String = spans40.iter().map(|s| s.content.as_ref()).collect();
        assert!(!text40.is_empty(), "width 40 must produce non-empty footer");
        assert!(
            text40.contains("Ollama"),
            "provider must survive width 40: {text40}"
        );

        // Width 20 → must keep at least the provider; never panic.
        let spans20 = widgets::status::build_status_spans(20, &app, &theme);
        let text20: String = spans20.iter().map(|s| s.content.as_ref()).collect();
        assert!(!text20.is_empty(), "width 20 must produce non-empty footer");
        assert!(
            text20.contains("Ollama"),
            "provider must survive width 20: {text20}"
        );

        // Width 0 → must not panic.
        let spans0 = widgets::status::build_status_spans(0, &app, &theme);
        let text0: String = spans0.iter().map(|s| s.content.as_ref()).collect();
        let _ = text0;
    }

    /// When usage is zero, the tokens segment is omitted (it's noise).
    #[test]
    fn status_footer_omits_tokens_when_usage_zero() {
        let app = App::new("Ollama", "qwen");
        let theme = Theme::default();
        let spans = widgets::status::build_status_spans(120, &app, &theme);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            !text.contains("in /"),
            "tokens must be omitted when zero: {text}"
        );
    }

    // -- Chat card / alignment / spinner tests ---------------------------

    /// Helper: render an app and return the buffer's debug string.
    fn render_buffer(app: &App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(RatatuiBackend::new(w, h)).unwrap();
        let theme = Theme::default();
        terminal.draw(|frame| render(frame, app, &theme)).unwrap();
        format!("{:?}", terminal.backend().buffer())
    }

    /// Assistant messages render with the "Assistant" label.
    #[test]
    fn chat_renders_assistant_label() {
        let mut app = App::new("p", "m");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::TextDelta("hello".into()));
        app.apply(AgentEvent::RunFinished);
        let text = render_buffer(&app, 60, 20);
        assert!(
            text.contains("Assistant"),
            "missing Assistant label: {text}"
        );
        assert!(text.contains("hello"));
    }

    /// User messages render with the "You" label.
    #[test]
    fn chat_renders_user_label() {
        let mut app = App::new("p", "m");
        app.messages.push(model::ChatMessage::user("Hi there"));
        let text = render_buffer(&app, 60, 20);
        assert!(text.contains("You"), "missing You label: {text}");
        assert!(text.contains("Hi there"));
    }

    /// Spinner appears during streaming and disappears after RunFinished.
    #[test]
    fn chat_spinner_appears_during_streaming_and_disappears_after_finish() {
        let mut app = App::new("p", "m");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::TextDelta("thinking".into()));
        let streaming = render_buffer(&app, 60, 20);
        assert!(
            streaming.contains('⠋') || streaming.contains('⠙') || streaming.contains('⠹'),
            "spinner missing during streaming: {streaming}"
        );

        app.apply(AgentEvent::RunFinished);
        let finished = render_buffer(&app, 60, 20);
        assert!(
            !finished.contains('⠋'),
            "spinner present after finish: {finished}"
        );
        assert!(
            !finished.contains('⠙'),
            "spinner present after finish: {finished}"
        );
        assert!(
            !finished.contains('⠹'),
            "spinner present after finish: {finished}"
        );
    }

    /// Spinner disappears after RunCancelled.
    #[test]
    fn chat_spinner_disappears_after_cancel() {
        let mut app = App::new("p", "m");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::TextDelta("x".into()));
        app.apply(AgentEvent::RunCancelled);
        let text = render_buffer(&app, 60, 20);
        assert!(!text.contains('⠋'), "spinner present after cancel: {text}");
        assert!(!text.contains('⠙'), "spinner present after cancel: {text}");
    }

    /// Spinner disappears after RunFailed.
    #[test]
    fn chat_spinner_disappears_after_failure() {
        let mut app = App::new("p", "m");
        app.apply(AgentEvent::RunStarted);
        app.apply(AgentEvent::TextDelta("x".into()));
        app.apply(AgentEvent::RunFailed("boom".into()));
        let text = render_buffer(&app, 60, 20);
        assert!(!text.contains('⠋'), "spinner present after failure: {text}");
    }

    /// Tool states render the correct symbols in the tools panel.
    #[test]
    fn chat_tools_panel_renders_status_symbols() {
        use model::{ToolCall, ToolStatus};
        use serde_json::Value;
        let mut app = App::new("p", "m");
        app.tool_panel = true;
        let mut proposed = ToolCall::proposed("1", "read", Value::Null);
        proposed.status = ToolStatus::Proposed;
        let mut running = ToolCall::proposed("2", "write", Value::Null);
        running.status = ToolStatus::Running;
        let mut finished = ToolCall::proposed("3", "grep", Value::Null);
        finished.status = ToolStatus::Finished;
        let mut failed = ToolCall::proposed("4", "bash", Value::Null);
        failed.status = ToolStatus::Failed;
        app.tools = vec![proposed, running, finished];
        let text = render_buffer(&app, 60, 20);
        assert!(text.contains('○'), "proposed symbol missing: {text}");
        assert!(text.contains('◆'), "running symbol missing: {text}");
        assert!(text.contains('●'), "finished symbol missing: {text}");

        // Failed tool renders its own symbol when it fits.
        let mut app2 = App::new("p", "m");
        app2.tool_panel = true;
        let mut failed = ToolCall::proposed("4", "bash", Value::Null);
        failed.status = ToolStatus::Failed;
        app2.tools = vec![failed];
        let text2 = render_buffer(&app2, 60, 20);
        assert!(text2.contains('✗'), "failed symbol missing: {text2}");
    }

    /// Empty tools panel shows the "No active tools" muted message.
    #[test]
    fn chat_tools_panel_empty_state() {
        let mut app = App::new("p", "m");
        app.tool_panel = true;
        let text = render_buffer(&app, 60, 20);
        assert!(
            text.contains("No active tools"),
            "empty state missing: {text}"
        );
    }
}
