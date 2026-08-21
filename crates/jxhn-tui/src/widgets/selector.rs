//! Provider, model, and settings selector modals.

use crate::model::{ProviderEntry, SettingsField, SettingsValues};
use crate::theme::Theme;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    text::{Line, Span},
    widgets::{
        Block, Borders, Clear, List, ListItem, ListState, Paragraph, StatefulWidget, Widget,
    },
};

/// Clamp a modal to the configured bounds: width ≤ 52, height ≤ area-4.
fn centered_area(area: Rect, rows: usize) -> Rect {
    let width = area.width.saturating_sub(8).min(52);
    let height = (rows as u16 + 4).min(area.height.saturating_sub(4));
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// Render the model selector modal with a current-value marker.
pub fn render_selector(
    frame: &mut Frame,
    area: Rect,
    options: &[impl AsRef<str>],
    selected: usize,
    current_index: Option<usize>,
    title: &str,
    theme: &Theme,
) {
    if options.is_empty() {
        render_empty(area, frame, title, "No models available.", theme);
        return;
    }
    let items: Vec<ListItem> = options
        .iter()
        .enumerate()
        .map(|(i, opt)| {
            let prefix = if Some(i) == current_index {
                "● "
            } else {
                "  "
            };
            ListItem::new(Line::from(vec![
                Span::styled(prefix, theme.accent()),
                Span::raw(opt.as_ref()),
            ]))
        })
        .collect();

    let mut state = ListState::default().with_selected(Some(selected));
    let modal_area = centered_area(area, options.len());
    Clear.render(modal_area, frame.buffer_mut());

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {title} "))
                .borders(Borders::ALL)
                .border_style(theme.panel_active()),
        )
        .highlight_style(theme.selected())
        .highlight_symbol("▸ ");

    StatefulWidget::render(list, modal_area, frame.buffer_mut(), &mut state);
}

/// Render the provider menu as a centered overlay.
/// Only `configured: true` entries are shown; the current provider is marked.
pub fn render_provider_menu(
    frame: &mut Frame,
    area: Rect,
    entries: &[ProviderEntry],
    selected: usize,
    current_display: &str,
    theme: &Theme,
) {
    let configured: Vec<&ProviderEntry> = entries.iter().filter(|e| e.configured).collect();
    if configured.is_empty() {
        render_empty(
            area,
            frame,
            "Select Provider",
            "No providers configured. Press Ctrl+P to set up.",
            theme,
        );
        return;
    }

    let items: Vec<ListItem> = configured
        .iter()
        .map(|e| {
            let prefix = if e.display_name == current_display {
                "● "
            } else {
                "  "
            };
            ListItem::new(Line::from(vec![
                Span::styled(prefix, theme.accent()),
                Span::raw(e.display_name.as_str()),
            ]))
        })
        .collect();

    let mut state = ListState::default().with_selected(Some(selected.min(configured.len() - 1)));
    let modal_area = centered_area(area, configured.len());
    Clear.render(modal_area, frame.buffer_mut());

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Select Provider ")
                .borders(Borders::ALL)
                .border_style(theme.panel_active()),
        )
        .highlight_style(theme.selected())
        .highlight_symbol("▸ ");

    StatefulWidget::render(list, modal_area, frame.buffer_mut(), &mut state);
}

/// Render the settings menu as formatted rows with current values and an apply action.
/// `selected` is the index into `SettingsField::ALL`.
pub fn render_settings_menu(
    frame: &mut Frame,
    area: Rect,
    values: SettingsValues,
    selected: usize,
    theme: &Theme,
) {
    let fields = SettingsField::ALL;
    let rows: Vec<ListItem> = fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let prefix = if i == selected { "▸ " } else { "  " };
            ListItem::new(Line::from(vec![
                Span::styled(prefix, theme.accent()),
                Span::raw(values.display_row(*f)),
            ]))
        })
        .collect();

    let mut state = ListState::default().with_selected(Some(selected.min(fields.len() - 1)));
    let modal_area = centered_area(area, fields.len() + 1);
    Clear.render(modal_area, frame.buffer_mut());

    // Split off a one-line hint area at the bottom.
    let chunks = Layout::vertical([Constraint::Min(3), Constraint::Length(1)]).split(modal_area);
    let list_area = chunks[0];
    let hint_area = chunks[1];

    let list = List::new(rows)
        .block(
            Block::default()
                .title(" Settings ")
                .borders(Borders::ALL)
                .border_style(theme.panel_active()),
        )
        .highlight_style(theme.selected())
        .highlight_symbol("▸ ");

    StatefulWidget::render(list, list_area, frame.buffer_mut(), &mut state);

    let hint = "↑↓ navigate · Enter cycle/apply · Esc cancel";
    let hint_line =
        Paragraph::new(Line::from(Span::styled(hint, theme.muted()))).alignment(Alignment::Center);
    frame.render_widget(hint_line, hint_area);
}

/// Render an empty-state modal with a single line of actionable text.
fn render_empty(area: Rect, frame: &mut Frame, title: &str, message: &str, theme: &Theme) {
    let modal_area = centered_area(area, 1);
    Clear.render(modal_area, frame.buffer_mut());
    let block = Block::default()
        .title(format!(" {title} "))
        .borders(Borders::ALL)
        .border_style(theme.panel_active());
    let inner = block.inner(modal_area);
    frame.render_widget(block, modal_area);
    let msg = Paragraph::new(Line::from(Span::styled(message, theme.muted())))
        .alignment(Alignment::Center);
    frame.render_widget(msg, inner);
}

// Suppress unused-import warnings for the helper styles used only in tests.
// Rust guideline compliant 2026-02-21
