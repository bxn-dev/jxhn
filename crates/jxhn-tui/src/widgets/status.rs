//! Bottom status bar with Ante-style dots.

use crate::{app::App, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
};

/// Render the status bar directly onto the frame.
pub fn render_status(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let status_text = match app.status {
        crate::model::RunStatus::Ready => {
            format!(
                "{} · {} · {} · {} · {} · tokens: {}/{} · ready",
                app.provider,
                app.model,
                "ctrl+c quit",
                "ctrl+p provider",
                "ctrl+m model",
                app.usage.input,
                app.usage.output,
            )
        }
        crate::model::RunStatus::Streaming => {
            format!(
                "{} · {} · {} · streaming",
                app.provider, app.model, "esc to cancel",
            )
        }
        crate::model::RunStatus::Cancelled => {
            format!("{} · {} · {} · cancelled", app.provider, app.model, "ready",)
        }
        crate::model::RunStatus::Failed => {
            format!("{} · {} · {} · failed", app.provider, app.model, "ready",)
        }
    };

    let line = Line::from(vec![Span::styled(status_text, theme.status())]);
    let paragraph = ratatui::widgets::Paragraph::new(line);

    frame.render_widget(paragraph, area);
}

// Rust guideline compliant 2026-02-21
