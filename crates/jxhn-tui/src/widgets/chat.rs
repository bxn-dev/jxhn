//! Chat conversation widget with card-based message rendering.
//!
//! Each message is rendered as a bordered card: assistant messages
//! left-aligned with a violet border, user messages right-aligned with a
//! gold border. A role label ("Assistant" / "You") prefixes the first line.
//! Markdown formatting is preserved via `tui_markdown::from_str`. While a
//! response is streaming, a spinner character is appended to the last
//! assistant line.

use crate::{
    app::{App, spinner_frame},
    model::ChatMessage,
    theme::Theme,
};
use jxhn_core::Role;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use tui_markdown::from_str;

/// A rendered message ready for display.
struct RenderedMessage<'a> {
    text: Text<'a>,
    alignment: Alignment,
    border_style: Style,
    height: u16,
}

/// Render the chat area directly onto the frame.
pub fn render_chat(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if area.height == 0 || app.messages.is_empty() {
        return;
    }
    let inner_width = area.width.saturating_sub(2) as usize;

    let items: Vec<RenderedMessage> = app
        .messages
        .iter()
        .map(|m| render_message(m, theme, app, inner_width))
        .collect();

    let total: u16 = items.iter().map(|i| i.height).sum();
    let (scroll, _) = visible_range(
        total as usize,
        app.chat_scroll,
        area.height as usize,
        app.user_scrolled,
    );

    let mut skip = scroll;
    let mut y = area.y;
    for item in items {
        let h = item.height as usize;
        if h > skip {
            let rect = Rect {
                x: area.x,
                y,
                width: area.width,
                height: item.height,
            };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(item.border_style);
            let paragraph = Paragraph::new(item.text.clone())
                .block(block)
                .alignment(item.alignment)
                .wrap(Wrap { trim: false });
            frame.render_widget(paragraph, rect);
            y = y.saturating_add(item.height);
            skip = 0;
            if y >= area.bottom() {
                break;
            }
        } else {
            skip -= h;
        }
    }
}

/// Build the rendered form of a single message.
fn render_message<'a>(
    msg: &'a ChatMessage,
    theme: &Theme,
    app: &App,
    inner_width: usize,
) -> RenderedMessage<'a> {
    match msg.role {
        Role::User => render_user_message(msg, theme, inner_width),
        Role::Assistant => render_assistant_message(msg, theme, app, inner_width),
        _ => render_other_message(msg, theme, inner_width),
    }
}

fn render_user_message<'a>(
    msg: &'a ChatMessage,
    theme: &Theme,
    inner_width: usize,
) -> RenderedMessage<'a> {
    let mut text = Text::default();
    text.lines
        .push(Line::from(Span::styled("You", theme.user_prefix())));
    for line in msg.content.lines() {
        text.lines
            .push(Line::from(Span::styled(line, theme.user_text())));
    }
    let height = estimate_height(&text, inner_width) + 2;
    RenderedMessage {
        text,
        alignment: Alignment::Right,
        border_style: theme.card_user(),
        height,
    }
}

fn render_assistant_message<'a>(
    msg: &'a ChatMessage,
    theme: &Theme,
    app: &App,
    inner_width: usize,
) -> RenderedMessage<'a> {
    let mut text = Text::default();
    text.lines.push(Line::from(Span::styled(
        "Assistant",
        theme.assistant_prefix(),
    )));

    if !msg.content.is_empty() {
        let mut md = from_str(&msg.content);
        for span in md.lines.iter_mut().flat_map(|l| &mut l.spans) {
            if span.style.fg.is_none() {
                span.style.fg = Some(theme.assistant);
            }
        }
        text.lines.extend(md.lines);
    }

    if let Some(reasoning) = &msg.reasoning {
        for line in reasoning.lines() {
            text.lines
                .push(Line::from(Span::styled(line, theme.reasoning())));
        }
    }

    if msg.streaming {
        let spinner = spinner_frame(app.frame_tick);
        let spinner_span = Span::styled(
            format!(" {spinner}"),
            theme.accent().add_modifier(Modifier::BOLD),
        );
        if let Some(last) = text.lines.last_mut() {
            last.spans.push(spinner_span);
        } else {
            text.lines.push(Line::from(spinner_span));
        }
    }

    let height = estimate_height(&text, inner_width) + 2;
    RenderedMessage {
        text,
        alignment: Alignment::Left,
        border_style: theme.card_assistant(),
        height,
    }
}

fn render_other_message<'a>(
    msg: &'a ChatMessage,
    theme: &Theme,
    inner_width: usize,
) -> RenderedMessage<'a> {
    let mut text = Text::default();
    text.lines.push(Line::from(Span::styled(
        format!("{}: {}", crate::model::role_label(msg.role), msg.content),
        theme.muted(),
    )));
    let height = estimate_height(&text, inner_width) + 2;
    RenderedMessage {
        text,
        alignment: Alignment::Left,
        border_style: theme.panel(),
        height,
    }
}

/// Estimate the number of rows a `Text` will occupy when wrapped at `width`.
fn estimate_height(text: &Text, width: usize) -> u16 {
    if width == 0 {
        return text.lines.len().max(1) as u16;
    }
    let mut count = 0usize;
    for line in &text.lines {
        let line_len: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
        if line_len == 0 {
            count += 1;
        } else {
            count += line_len.div_ceil(width);
        }
    }
    count.max(1) as u16
}

/// Compute visible range for virtual scrolling.
///
/// `total_lines` is the count of items (messages or rows).
/// `scroll` is the offset from the top.
/// `visible_height` is the number of items that fit in the viewport.
#[must_use]
pub fn visible_range(
    total_lines: usize,
    scroll: usize,
    visible_height: usize,
    user_scrolled: bool,
) -> (usize, usize) {
    if total_lines == 0 || visible_height == 0 {
        return (0, 0);
    }
    if total_lines <= visible_height {
        return (0, total_lines);
    }
    let start = if user_scrolled {
        scroll.min(total_lines)
    } else {
        scroll.min(total_lines.saturating_sub(visible_height))
    };
    let end = (start + visible_height).min(total_lines);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::Role;
    use ratatui::style::Modifier;

    fn make_message(role: Role, content: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: content.into(),
            streaming: false,
            reasoning: None,
        }
    }

    #[test]
    fn user_message_is_right_aligned_with_label() {
        let theme = Theme::default();
        let msg = make_message(Role::User, "Hello world");
        let rendered = render_message(&msg, &theme, &App::new("p", "m"), 40);
        assert_eq!(rendered.alignment, Alignment::Right);
        assert_eq!(rendered.border_style.fg, Some(theme.user));
        assert!(!rendered.text.lines.is_empty());
        let first = rendered.text.lines.first().unwrap();
        let label: String = first.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(label, "You");
    }

    #[test]
    fn assistant_message_is_left_aligned_with_label() {
        let theme = Theme::default();
        let msg = make_message(Role::Assistant, "Hi there");
        let rendered = render_message(&msg, &theme, &App::new("p", "m"), 40);
        assert_eq!(rendered.alignment, Alignment::Left);
        assert_eq!(rendered.border_style.fg, Some(theme.assistant));
        let first = rendered.text.lines.first().unwrap();
        let label: String = first.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(label, "Assistant");
    }

    #[test]
    fn assistant_markdown_is_preserved() {
        let theme = Theme::default();
        let msg = make_message(Role::Assistant, "# Heading\n\n**bold**");
        let rendered = render_message(&msg, &theme, &App::new("p", "m"), 40);
        let all_text: String = rendered
            .text
            .lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.as_ref())
            .collect();
        assert!(all_text.contains("Heading"));
        assert!(all_text.contains("bold"));
        assert!(!all_text.contains("**"));
        assert!(
            rendered
                .text
                .lines
                .iter()
                .flat_map(|l| &l.spans)
                .any(|s| s.content == "bold" && s.style.add_modifier.contains(Modifier::BOLD))
        );
    }

    #[test]
    fn streaming_message_has_spinner() {
        let theme = Theme::default();
        let mut msg = make_message(Role::Assistant, "Thinking...");
        msg.streaming = true;
        let app = App::new("p", "m");
        let rendered = render_message(&msg, &theme, &app, 40);
        let last_line = rendered.text.lines.last().unwrap();
        let last_text: String = last_line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(last_text.contains('⠋') || last_text.contains('⠙') || last_text.contains('⠹'));
    }

    #[test]
    fn non_streaming_message_has_no_spinner() {
        let theme = Theme::default();
        let msg = make_message(Role::Assistant, "Done.");
        let rendered = render_message(&msg, &theme, &App::new("p", "m"), 40);
        let all_text: String = rendered
            .text
            .lines
            .iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.as_ref())
            .collect();
        assert!(!all_text.contains('⠋'));
        assert!(!all_text.contains('⠙'));
    }

    #[test]
    fn estimate_height_wraps_long_lines() {
        let mut text = Text::default();
        text.lines
            .push(Line::from(Span::raw("aaaaaaaaaaaaaaaaaaaa")));
        assert_eq!(estimate_height(&text, 10), 2);
        assert_eq!(estimate_height(&text, 20), 1);
        assert_eq!(estimate_height(&text, 5), 4);
    }

    #[test]
    fn estimate_height_counts_empty_lines() {
        let mut text = Text::default();
        text.lines.push(Line::raw(""));
        text.lines.push(Line::raw("hi"));
        assert_eq!(estimate_height(&text, 10), 2);
    }

    #[test]
    fn visible_range_keeps_manual_scroll_offset() {
        assert_eq!(visible_range(20, 15, 5, false), (15, 20));
        assert_eq!(visible_range(20, 15, 5, true), (15, 20));
    }
}

// Rust guideline compliant 2026-02-21
