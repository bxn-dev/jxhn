//! Composer input widget with bordered block, placeholder, and work indicator.

use crate::{app::App, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Render the composer widget directly onto the frame.
pub fn render_composer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let input_style = if app.running {
        theme.dim()
    } else {
        theme.text()
    };

    let mut lines = Text::default();

    // Work indicator: first line inside the composer block when streaming.
    // Spinner animates via `app.frame_tick`; we use modulo on the spinner
    // character set defined in `app::SPINNER`.
    if app.running {
        let spinner = crate::app::spinner_frame(app.frame_tick);
        let indicator = format!("{spinner} Working...");
        lines.lines.push(Line::from(vec![Span::styled(
            indicator,
            theme.accent().add_modifier(Modifier::BOLD),
        )]));
    }

    // Slash command preview
    let matches = app.slash_matches();
    if !matches.is_empty() && !app.running {
        for (i, (name, desc)) in matches.iter().enumerate() {
            let is_selected = app.slash_selected == Some(i);
            let name_style = if is_selected {
                Style::default()
                    .fg(theme.background)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                theme.accent()
            };
            let prefix = if is_selected { " ▸ " } else { "   " };
            lines.lines.push(Line::from(vec![
                Span::raw(prefix),
                Span::styled(*name, name_style),
                Span::styled(format!(" {desc}"), theme.slash_preview()),
            ]));
        }
        // Separator
        lines.lines.push(Line::default());
    }

    // Input line. Placeholder when empty + idle; dim text when streaming;
    // "Waiting for response..." when streaming and input already cleared.
    let prompt = "> ";
    let input_text = if app.running {
        if app.input.is_empty() {
            "Waiting for response...".to_string()
        } else {
            app.input.clone()
        }
    } else if app.input.is_empty() {
        "Enter message...".to_string()
    } else {
        app.input.clone()
    };

    let placeholder_style = theme.dim();
    let line_style = if app.input.is_empty() && !app.running {
        placeholder_style
    } else {
        input_style
    };

    for line in input_text.lines() {
        lines.lines.push(Line::from(vec![
            Span::styled(prompt, theme.user_prefix()),
            Span::styled(line, line_style),
        ]));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.composer_border());

    let paragraph = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });

    frame.render_widget(paragraph, area);
}

// Rust guideline compliant 2026-02-21
