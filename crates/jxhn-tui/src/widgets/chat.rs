//! Chat conversation widget with Ante-style formatting.

use crate::{app::App, model::role_label, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Paragraph, Wrap},
};
use tui_markdown::from_str;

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

fn build_chat_lines<'a>(app: &'a App, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines = Vec::new();

    for message in &app.messages {
        match message.role {
            jxhn_core::Role::User => {
                for (index, content) in message.content.lines().enumerate() {
                    lines.push(Line::from(vec![
                        Span::styled(if index == 0 { "> " } else { "  " }, theme.user_prefix()),
                        Span::styled(content, theme.user_text()),
                    ]));
                }
            }
            jxhn_core::Role::Assistant => {
                if !message.content.is_empty() {
                    lines.extend(assistant_lines(&message.content, theme));
                }

                if let Some(reasoning) = &message.reasoning {
                    for (index, content) in reasoning.lines().enumerate() {
                        lines.push(Line::from(vec![
                            Span::styled(
                                if index == 0 { "  ◆ " } else { "    " },
                                theme.reasoning(),
                            ),
                            Span::styled(content, theme.reasoning()),
                        ]));
                    }
                }

                if message.streaming {
                    let cursor = if (app.frame_tick / 4).is_multiple_of(2) {
                        "█"
                    } else {
                        " "
                    };
                    lines.push(Line::from(Span::styled(
                        format!("  {cursor}"),
                        theme.cursor(),
                    )));
                }
            }
            _ => lines.push(Line::from(Span::styled(
                format!("{}: {}", role_label(message.role), message.content),
                theme.muted(),
            ))),
        }
        lines.push(Line::default());
    }

    lines
}

fn assistant_lines<'a>(content: &'a str, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines = from_str(content).lines;
    for (index, line) in lines.iter_mut().enumerate() {
        for span in &mut line.spans {
            if span.style.fg.is_none() {
                span.style.fg = Some(theme.assistant);
            }
        }
        line.spans.insert(
            0,
            Span::styled(
                if index == 0 { "● " } else { "  " },
                theme.assistant_prefix(),
            ),
        );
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Modifier;

    #[test]
    fn renders_assistant_markdown() {
        let lines = assistant_lines(
            "# Heading\n\n- item with **bold**\n\n```rust\nlet x = 1;\n```",
            &Theme::default(),
        );
        let text = lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect::<String>();

        assert!(text.starts_with("● "));
        assert!(text.contains("Heading"));
        assert!(text.contains("let x = 1;"));
        assert!(!text.contains("**"));
        assert!(lines.iter().flat_map(|line| &line.spans).any(|span| {
            span.content == "bold" && span.style.add_modifier.contains(Modifier::BOLD)
        }));
    }
}

// Rust guideline compliant 2026-02-21
