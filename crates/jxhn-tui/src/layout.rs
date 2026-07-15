//! Responsive layout calculations.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Minimum chat height.
const MIN_CHAT_HEIGHT: u16 = 4;
/// Composer height.
const COMPOSER_HEIGHT: u16 = 3;
/// Status bar height.
const STATUS_HEIGHT: u16 = 1;

/// Calculated layout regions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppLayout {
    pub chat: Rect,
    pub composer: Rect,
    pub status: Rect,
}

impl AppLayout {
    /// Compute layout from terminal area.
    #[must_use]
    pub fn compute(area: Rect) -> Self {
        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(MIN_CHAT_HEIGHT),
                Constraint::Length(COMPOSER_HEIGHT),
                Constraint::Length(STATUS_HEIGHT),
            ])
            .split(area);

        Self {
            chat: vertical[0],
            composer: vertical[1],
            status: vertical[2],
        }
    }
}

// Rust guideline compliant 2026-02-21
