//! Interactive provider setup.

use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::Rect,
    text::Line,
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Widget},
};
use std::{fmt, io};

/// Configuration chosen in the provider setup TUI.
pub enum ProviderSetup {
    OpenAiApi { base_url: String, api_key: String },
    ChatGptBrowser,
    ChatGptDevice,
    Ollama { base_url: String, api_key: String },
    Cancel,
}

impl fmt::Debug for ProviderSetup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenAiApi { base_url, .. } => formatter
                .debug_struct("OpenAiApi")
                .field("base_url", base_url)
                .field("api_key", &"<redacted>")
                .finish(),
            Self::ChatGptBrowser => formatter.write_str("ChatGptBrowser"),
            Self::ChatGptDevice => formatter.write_str("ChatGptDevice"),
            Self::Ollama { base_url, .. } => formatter
                .debug_struct("Ollama")
                .field("base_url", base_url)
                .field("api_key", &"<redacted>")
                .finish(),
            Self::Cancel => formatter.write_str("Cancel"),
        }
    }
}

enum Step {
    Provider(usize),
    OpenAiUrl(String, bool),
    OpenAiKey { base_url: String, value: String },
    OllamaUrl(String, bool),
    OllamaKey { base_url: String, value: String },
}

const OPTIONS: [&str; 5] = [
    "OpenAI — API key",
    "OpenAI — ChatGPT browser login",
    "OpenAI — ChatGPT device login",
    "Ollama — server",
    "Cancel",
];

/// Runs the first-run and settings provider wizard.
///
/// # Errors
/// Returns terminal input or rendering errors.
pub fn configure_providers(openai_url: &str, ollama_url: &str) -> Result<ProviderSetup> {
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let result = setup_loop(&mut terminal, openai_url, ollama_url);
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
    result
}

fn setup_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    openai_url: &str,
    ollama_url: &str,
) -> Result<ProviderSetup> {
    let mut step = Step::Provider(0);
    loop {
        terminal.draw(|frame| render(frame, &step))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match &mut step {
            Step::Provider(index) => match key.code {
                KeyCode::Esc => return Ok(ProviderSetup::Cancel),
                KeyCode::Up | KeyCode::Char('k') => {
                    *index = (*index + OPTIONS.len() - 1) % OPTIONS.len()
                }
                KeyCode::Down | KeyCode::Char('j') => *index = (*index + 1) % OPTIONS.len(),
                KeyCode::Enter => match *index {
                    0 => step = Step::OpenAiUrl(openai_url.to_owned(), true),
                    1 => return Ok(ProviderSetup::ChatGptBrowser),
                    2 => return Ok(ProviderSetup::ChatGptDevice),
                    3 => step = Step::OllamaUrl(ollama_url.to_owned(), true),
                    _ => return Ok(ProviderSetup::Cancel),
                },
                _ => {}
            },
            Step::OpenAiUrl(value, fresh) => match key.code {
                KeyCode::Esc => step = Step::Provider(0),
                KeyCode::Enter if valid_url(value) => {
                    step = Step::OpenAiKey {
                        base_url: value.clone(),
                        value: String::new(),
                    };
                }
                KeyCode::Backspace => {
                    if *fresh {
                        value.clear();
                        *fresh = false;
                    } else {
                        value.pop();
                    }
                }
                KeyCode::Char(character) => {
                    if *fresh {
                        value.clear();
                        *fresh = false;
                    }
                    value.push(character);
                }
                _ => {}
            },
            Step::OpenAiKey { base_url, value } => match key.code {
                KeyCode::Esc => step = Step::Provider(0),
                KeyCode::Enter if !value.trim().is_empty() => {
                    return Ok(ProviderSetup::OpenAiApi {
                        base_url: base_url.clone(),
                        api_key: value.clone(),
                    });
                }
                KeyCode::Backspace => {
                    value.pop();
                }
                KeyCode::Char(character) => value.push(character),
                _ => {}
            },
            Step::OllamaUrl(value, fresh) => match key.code {
                KeyCode::Esc => step = Step::Provider(0),
                KeyCode::Enter if valid_url(value) => {
                    step = Step::OllamaKey {
                        base_url: value.clone(),
                        value: String::new(),
                    };
                }
                KeyCode::Backspace => {
                    if *fresh {
                        value.clear();
                        *fresh = false;
                    } else {
                        value.pop();
                    }
                }
                KeyCode::Char(character) => {
                    if *fresh {
                        value.clear();
                        *fresh = false;
                    }
                    value.push(character);
                }
                _ => {}
            },
            Step::OllamaKey { base_url, value } => match key.code {
                KeyCode::Esc => step = Step::Provider(0),
                KeyCode::Enter => {
                    return Ok(ProviderSetup::Ollama {
                        base_url: base_url.clone(),
                        api_key: value.clone(),
                    });
                }
                KeyCode::Backspace => {
                    value.pop();
                }
                KeyCode::Char(character) => value.push(character),
                _ => {}
            },
        }
    }
}

fn valid_url(value: &str) -> bool {
    value.starts_with("http://") || value.starts_with("https://")
}

fn render(frame: &mut Frame<'_>, step: &Step) {
    let area = centered(frame.area(), 72, 12);
    Clear.render(area, frame.buffer_mut());
    match step {
        Step::Provider(index) => {
            let items = OPTIONS.into_iter().enumerate().map(|(item, text)| {
                ListItem::new(format!("{} {text}", if item == *index { "▸" } else { " " }))
            });
            frame.render_widget(
                List::new(items).block(
                    Block::default()
                        .title(" Provider setup ")
                        .borders(Borders::ALL),
                ),
                area,
            );
        }
        Step::OpenAiUrl(value, _) => render_input(
            frame,
            area,
            " OpenAI API base URL ",
            value,
            false,
            "Enter: continue · Esc: back",
        ),
        Step::OpenAiKey { value, .. } => render_input(
            frame,
            area,
            " OpenAI API key ",
            value,
            true,
            "Enter: save · Esc: back",
        ),
        Step::OllamaUrl(value, _) => render_input(
            frame,
            area,
            " Ollama base URL ",
            value,
            false,
            "Enter: continue · Esc: back",
        ),
        Step::OllamaKey { value, .. } => render_input(
            frame,
            area,
            " Ollama API key (optional) ",
            value,
            true,
            "Enter: save empty/local · Esc: back",
        ),
    }
}

fn render_input(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    value: &str,
    secret: bool,
    help: &str,
) {
    let shown = if secret {
        "•".repeat(value.chars().count())
    } else {
        value.to_owned()
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(""),
            Line::from(format!("> {shown}")),
            Line::from(""),
            Line::from(help),
        ])
        .block(Block::default().title(title).borders(Borders::ALL)),
        area,
    );
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2));
    let height = height.min(area.height.saturating_sub(2));
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

// Rust guideline compliant 2026-02-21

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_http_urls_only() {
        assert!(valid_url("http://localhost:11434"));
        assert!(valid_url("https://ollama.com/api"));
        assert!(!valid_url("file:///tmp/socket"));
    }

    #[test]
    fn debug_redacts_keys() {
        let setup = ProviderSetup::OpenAiApi {
            base_url: "https://api.openai.com/v1".into(),
            api_key: "secret".into(),
        };
        assert!(!format!("{setup:?}").contains("secret"));
    }
}
