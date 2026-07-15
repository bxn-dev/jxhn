//! Provider and model selector modal.

use crate::theme::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Clear, List, ListItem, ListState, StatefulWidget, Widget},
};

/// Render the selector modal directly onto the frame.
pub fn render_selector(
    frame: &mut Frame,
    area: Rect,
    options: &[impl AsRef<str>],
    selected: usize,
    title: &str,
    theme: &Theme,
) {
    let items: Vec<ListItem> = options
        .iter()
        .map(|opt| ListItem::new(Line::from(Span::raw(opt.as_ref()))))
        .collect();

    let mut state = ListState::default().with_selected(Some(selected));

    let modal_area = centered_area(area, options.len());
    Clear.render(modal_area, frame.buffer_mut());

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {title} "))
                .borders(ratatui::widgets::Borders::ALL)
                .border_style(theme.panel_active()),
        )
        .highlight_style(theme.selected())
        .highlight_symbol(" ▸ ");

    StatefulWidget::render(list, modal_area, frame.buffer_mut(), &mut state);
}

fn centered_area(area: Rect, options: usize) -> Rect {
    let width = area.width.saturating_sub(8).min(52);
    let height = (options as u16 + 4).min(area.height.saturating_sub(4));
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

// Rust guideline compliant 2026-02-21
