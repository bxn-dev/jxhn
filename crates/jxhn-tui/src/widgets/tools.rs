//! Tool activity widget — compact vertical list with status symbols.

use crate::{app::App, model::ToolStatus, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Render tool activity directly onto the frame.
///
/// When no tools are tracked, a muted "No active tools" line is shown
/// inside a bordered panel so the user can see the region is intentional.
pub fn render_tools(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.panel())
        .title(Span::styled(" Tools ", theme.muted()));

    let mut text = Text::default();

    if app.tools.is_empty() {
        text.lines
            .push(Line::from(Span::styled("No active tools", theme.dim())));
    } else {
        for tool in &app.tools {
            let (symbol, style) = match tool.status {
                ToolStatus::Proposed => ("○", theme.warning()),
                ToolStatus::Running => ("◆", theme.tool()),
                ToolStatus::Finished => ("●", theme.success()),
                ToolStatus::Failed => ("✗", theme.error()),
            };
            text.lines.push(Line::from(vec![
                Span::styled(symbol, style),
                Span::raw(" "),
                Span::styled(tool.name.as_str(), theme.text()),
            ]));
        }
    }

    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: false }),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ToolCall;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend as RatatuiBackend;
    use serde_json::Value;

    fn render_to_string(app: &App) -> String {
        let mut terminal = Terminal::new(RatatuiBackend::new(40, 8)).unwrap();
        let theme = Theme::default();
        terminal
            .draw(|f| render_tools(f, f.area(), app, &theme))
            .unwrap();
        format!("{:?}", terminal.backend().buffer())
    }

    #[test]
    fn empty_state_shows_no_active_tools() {
        let app = App::new("p", "m");
        let text = render_to_string(&app);
        assert!(text.contains("No active tools"));
        assert!(text.contains("Tools"));
    }

    #[test]
    fn proposed_tool_shows_circle() {
        let mut app = App::new("p", "m");
        app.tools
            .push(ToolCall::proposed("1", "read_file", Value::Null));
        let text = render_to_string(&app);
        assert!(text.contains('○'));
        assert!(text.contains("read_file"));
    }

    #[test]
    fn running_tool_shows_diamond() {
        let mut app = App::new("p", "m");
        let mut tool = ToolCall::proposed("1", "write_file", Value::Null);
        tool.status = ToolStatus::Running;
        app.tools.push(tool);
        let text = render_to_string(&app);
        assert!(text.contains('◆'));
        assert!(text.contains("write_file"));
    }

    #[test]
    fn finished_tool_shows_filled_circle() {
        let mut app = App::new("p", "m");
        let mut tool = ToolCall::proposed("1", "grep", Value::Null);
        tool.status = ToolStatus::Finished;
        app.tools.push(tool);
        let text = render_to_string(&app);
        assert!(text.contains('●'));
    }

    #[test]
    fn failed_tool_shows_cross() {
        let mut app = App::new("p", "m");
        let mut tool = ToolCall::proposed("1", "bash", Value::Null);
        tool.status = ToolStatus::Failed;
        app.tools.push(tool);
        let text = render_to_string(&app);
        assert!(text.contains('✗'));
    }
}

// Rust guideline compliant 2026-02-21
