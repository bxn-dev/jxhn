//! Composer input widget with Ante-style prompt and slash command preview.

use crate::{app::App, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span, Text},
    widgets::{Block, Paragraph, Wrap},
};

/// Render the composer widget directly onto the frame.
pub fn render_composer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let style = if app.running {
        theme.dim()
    } else {
        theme.text()
    };

    let mut lines = Text::default();

    // Slash command preview
    let matches = app.slash_matches();
    if !matches.is_empty() && !app.running {
        for (i, (name, desc)) in matches.iter().enumerate() {
            let is_selected = app.slash_selected == Some(i);
            let name_style = if is_selected {
                Style::default()
                    .fg(theme.background)
                    .bg(theme.accent)
                    .add_modifier(ratatui::style::Modifier::BOLD)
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

    // Input line with ">" prompt
    let prompt = "> ";
    let input_text = if app.input.is_empty() && !app.running {
        "|".to_string()
    } else {
        app.input.clone()
    };

    for line in input_text.lines() {
        lines.lines.push(Line::from(vec![
            Span::styled(prompt, theme.user_prefix()),
            Span::styled(line, style),
        ]));
    }

    let paragraph = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(ratatui::widgets::Borders::LEFT)
                .border_style(theme.composer_border()),
        )
        .wrap(Wrap { trim: false });

    frame.render_widget(paragraph, area);
}

// Rust guideline compliant 2026-02-21
