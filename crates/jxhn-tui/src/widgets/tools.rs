//! Tool activity widget — minimal Ante-style rendering.

use crate::{app::App, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::Paragraph,
};

#[allow(dead_code)]
/// Render minimal tool activity directly onto the frame.
pub fn render_tools(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.tools.is_empty() {
        return;
    }

    let mut lines = Vec::new();
    for tool in &app.tools {
        use crate::model::ToolStatus;
        let status = match tool.status {
            ToolStatus::Proposed => Span::styled("○ proposed", theme.warning()),
            ToolStatus::Running => Span::styled("◆ running", theme.tool()),
            ToolStatus::Finished => Span::styled("● finished", theme.success()),
            ToolStatus::Failed => Span::styled("✗ failed", theme.error()),
        };
        lines.push(Line::from(vec![
            Span::styled("  ", theme.dim()),
            status,
            Span::styled(format!(" {} ", tool.name), theme.text()),
        ]));
    }

    if !lines.is_empty() {
        let mut text = Text::default();
        for line in lines {
            text.lines.push(line);
        }
        frame.render_widget(Paragraph::new(text), area);
    }
}

// Rust guideline compliant 2026-02-21
