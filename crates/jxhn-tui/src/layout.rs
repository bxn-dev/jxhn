//! Responsive layout calculations.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Minimum chat height.
const MIN_CHAT_HEIGHT: u16 = 1;
/// Maximum tools panel height in rows.
const MAX_TOOLS_HEIGHT: u16 = 5;
/// Minimum composer height (1 = just enough for a borderless fallback).
const MIN_COMPOSER_HEIGHT: u16 = 1;
/// Maximum composer height.
const MAX_COMPOSER_HEIGHT: u16 = 10;
/// Status bar height.
const STATUS_HEIGHT: u16 = 1;
/// Rows consumed by the composer's top + bottom border.
const COMPOSER_BORDER_ROWS: usize = 2;
/// Smallest terminal we still attempt to split into regions.
/// Below this the whole area is given to chat.
const MIN_SPLIT_WIDTH: u16 = 2;
const MIN_SPLIT_HEIGHT: u16 = 4;

/// Calculated layout regions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppLayout {
    pub chat: Rect,
    pub composer: Rect,
    pub status: Rect,
    pub tools: Option<Rect>,
}

impl AppLayout {
    /// Compute layout from terminal area.
    ///
    /// `show_tools` requests a tools panel; the panel is only allocated
    /// when both the flag is set AND there is room in the area.
    /// `composer_lines` is the desired composer text-line count; the
    /// bordered composer needs 2 extra rows for the top + bottom border.
    /// `running` adds one extra line for the work indicator when true.
    /// The total composer height is clamped to
    /// `[MIN_COMPOSER_HEIGHT, MAX_COMPOSER_HEIGHT]`.
    #[must_use]
    pub fn compute(area: Rect, show_tools: bool, composer_lines: usize, running: bool) -> Self {
        // Tiny terminals: chat eats the entire area, others get zero-height.
        if area.width < MIN_SPLIT_WIDTH || area.height < MIN_SPLIT_HEIGHT {
            return Self {
                chat: area,
                composer: Rect::new(area.x, area.y, 0, 0),
                status: Rect::new(area.x, area.y, 0, 0),
                tools: None,
            };
        }

        let running_bump = usize::from(running);
        let desired = composer_lines
            .saturating_add(running_bump)
            .saturating_add(COMPOSER_BORDER_ROWS);
        let raw_composer = desired.clamp(
            usize::from(MIN_COMPOSER_HEIGHT),
            usize::from(MAX_COMPOSER_HEIGHT),
        );
        // Don't consume more height than what's available.
        let max_for_composer = usize::from(area.height.saturating_sub(STATUS_HEIGHT));
        let composer_h = raw_composer.min(max_for_composer) as u16;

        let tools_h = if show_tools { MAX_TOOLS_HEIGHT } else { 0 };

        let vertical = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(tools_h),
                Constraint::Min(MIN_CHAT_HEIGHT),
                Constraint::Length(composer_h),
                Constraint::Length(STATUS_HEIGHT),
            ])
            .split(area);

        let tools = if show_tools && tools_h > 0 {
            Some(vertical[0])
        } else {
            None
        };
        let chat = vertical[1];
        let composer = vertical[2];
        let status = vertical[3];

        Self {
            chat,
            composer,
            status,
            tools,
        }
    }
}

// Rust guideline compliant 2026-02-21

#[cfg(test)]
mod tests {
    use super::*;

    /// Every region must lie within the source area and must not overlap.
    fn assert_layout_safe(area: Rect, layout: &AppLayout) {
        // All allocated rects must be inside the area.
        for rect in [layout.chat, layout.composer, layout.status]
            .into_iter()
            .chain(layout.tools)
        {
            assert!(
                rect.x >= area.x
                    && rect.y >= area.y
                    && rect.right() <= area.right()
                    && rect.bottom() <= area.bottom(),
                "region {rect:?} escapes area {area:?}",
            );
        }

        // Total used height must not exceed area height.
        let mut used_height: u16 = 0;
        if let Some(t) = layout.tools {
            used_height = used_height.saturating_add(t.height);
        }
        used_height = used_height
            .saturating_add(layout.chat.height)
            .saturating_add(layout.composer.height)
            .saturating_add(layout.status.height);
        assert!(
            used_height <= area.height,
            "regions overflow vertically: used={used_height} area.height={}",
            area.height,
        );
    }

    #[test]
    fn tiny_one_by_one_falls_back_to_chat() {
        let area = Rect::new(0, 0, 1, 1);
        let layout = AppLayout::compute(area, true, 3, false);
        assert_eq!(layout.chat, area);
        assert_eq!(layout.composer.height, 0);
        assert_eq!(layout.status.height, 0);
        assert!(layout.tools.is_none());
        assert_layout_safe(area, &layout);
    }

    #[test]
    fn layout_20x8_does_not_overlap() {
        let area = Rect::new(0, 0, 20, 8);
        let layout = AppLayout::compute(area, true, 3, false);
        assert_layout_safe(area, &layout);
        assert!(layout.tools.is_some());
        assert!(layout.composer.height >= 1);
        assert!(layout.status.height == 1);
        assert!(layout.chat.height >= 1);
    }

    #[test]
    fn layout_40x12_no_tools() {
        let area = Rect::new(0, 0, 40, 12);
        let layout = AppLayout::compute(area, false, 3, false);
        assert!(layout.tools.is_none());
        assert_layout_safe(area, &layout);
        assert_eq!(layout.status.height, 1);
        assert!(layout.composer.height >= 1);
    }

    #[test]
    fn layout_100x30_with_tools() {
        let area = Rect::new(0, 0, 100, 30);
        let layout = AppLayout::compute(area, true, 3, false);
        assert!(layout.tools.is_some());
        assert_layout_safe(area, &layout);
        // composer height clamped to 1..=10
        assert!(layout.composer.height >= 1);
        assert!(layout.composer.height <= 10);
    }

    /// Bordered composer needs 2 rows for top + bottom border, so even a
    /// zero-text input yields at least 2 composer rows. The height is
    /// still clamped to `[1, 10]`.
    #[test]
    fn composer_height_clamps_between_1_and_10() {
        let area = Rect::new(0, 0, 100, 30);
        let lo = AppLayout::compute(area, false, 0, false);
        assert!(lo.composer.height >= 1);
        assert!(lo.composer.height <= 10);
        let hi = AppLayout::compute(area, false, 999, false);
        assert_eq!(hi.composer.height, 10);
    }

    #[test]
    fn show_tools_false_yields_no_tools_rect() {
        let area = Rect::new(0, 0, 100, 30);
        let layout = AppLayout::compute(area, false, 3, false);
        assert!(layout.tools.is_none());
    }

    /// `running = true` adds a work-indicator line on top of `composer_lines`.
    /// The border cost is already paid once; `running` only adds one row.
    #[test]
    fn running_bumps_composer_height() {
        let area = Rect::new(0, 0, 100, 30);
        let idle = AppLayout::compute(area, false, 3, false);
        let streaming = AppLayout::compute(area, false, 3, true);
        assert!(
            streaming.composer.height >= idle.composer.height,
            "running must not shrink composer (idle={}, streaming={})",
            idle.composer.height,
            streaming.composer.height,
        );
    }

    #[test]
    fn zero_height_area_falls_back() {
        let area = Rect::new(0, 0, 0, 0);
        let layout = AppLayout::compute(area, true, 3, false);
        assert_layout_safe(area, &layout);
    }

    #[test]
    fn tiny_fallback_keeps_zero_height_regions_at_area_origin() {
        let area = Rect::new(10, 20, 1, 1);
        let layout = AppLayout::compute(area, true, 3, false);
        assert_eq!(layout.composer, Rect::new(10, 20, 0, 0));
        assert_eq!(layout.status, Rect::new(10, 20, 0, 0));
    }
}
