//! Chat conversation widget with Ante-style formatting.

use crate::{app::App, model::role_label, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Paragraph, Wrap},
};

/// Render the chat area directly onto the frame.
pub fn render_chat(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let lines = build_chat_lines(app, theme);
    let mut text = Text::default();
    for line in lines {
        text.lines.push(line);
    }

    let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });

    frame.render_widget(paragraph, area);
}

fn build_chat_lines<'a>(app: &'a App, theme: &'a Theme) -> Vec<Line<'a>> {
    if app.messages.is_empty() {
        return Vec::new();
    }

    let mut lines = Vec::new();

    for msg in &app.messages {
        match msg.role {
            jxhn_core::Role::User => {
                // User: "> content" in gold
                lines.push(Line::from(vec![
                    Span::styled("> ", theme.user_prefix()),
                    Span::styled(&msg.content, theme.user_text()),
                ]));
            }
            jxhn_core::Role::Assistant => {
                // Assistant: "● content" in light violet
                if !msg.content.is_empty() {
                    lines.push(Line::from(vec![
                        Span::styled("● ", theme.assistant_prefix()),
                        Span::styled(&msg.content, theme.assistant_text()),
                    ]));
                }

                // Reasoning block if present
                if let Some(ref reasoning) = msg.reasoning
                    && !reasoning.is_empty()
                {
                    lines.push(Line::from(vec![
                        Span::styled("  ◆ ", theme.reasoning()),
                        Span::styled(reasoning, theme.reasoning()),
                    ]));
                }

                // Streaming cursor for active assistant message
                if msg.streaming {
                    let cursor = if (app.frame_tick / 4).is_multiple_of(2) {
                        "█"
                    } else {
                        " "
                    };
                    lines.push(Line::from(vec![Span::styled(cursor, theme.cursor())]));
                }
            }
            _ => {
                lines.push(Line::from(vec![Span::styled(
                    format!("{}: {}", role_label(msg.role), msg.content),
                    theme.muted(),
                )]));
            }
        }

        // Spacer between messages
        lines.push(Line::default());
    }

    lines
}

/// Compute visible range for virtual scrolling.
#[allow(dead_code)]
#[must_use]
pub fn visible_range(total_lines: usize, scroll: usize, visible_height: usize) -> (usize, usize) {
    if total_lines <= visible_height {
        return (0, total_lines);
    }
    let start = scroll.min(total_lines.saturating_sub(visible_height));
    let end = (start + visible_height).min(total_lines);
    (start, end)
}

// Rust guideline compliant 2026-02-21
