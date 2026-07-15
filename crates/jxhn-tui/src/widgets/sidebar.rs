//! Session sidebar widget — intentionally empty for Ante-style minimal layout.

use ratatui::{Frame, layout::Rect};

#[allow(dead_code)]
/// Render nothing. Sidebar is not used in Ante-style layout.
pub fn render_sidebar(_frame: &mut Frame, _area: Rect) {}

// Rust guideline compliant 2026-02-21
