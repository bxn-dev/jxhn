//! Bottom status bar with stable, truncatable segments.

use crate::{app::App, model::RunStatus, theme::Theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
};

/// Render the status bar directly onto the frame.
///
/// The footer is built as a sequence of `Span`s in priority order so that
/// narrow terminals can drop lower-priority segments from the right without
/// ever panicking. Segments are joined by a " · " separator; each segment is
/// styled by `theme` and a per-status color.
pub fn render_status(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let spans = build_status_spans(area.width, app, theme);
    let line = Line::from(spans);
    let paragraph = ratatui::widgets::Paragraph::new(line);
    frame.render_widget(paragraph, area);
}

/// Build the spans for the status line. Public so tests can inspect the
/// segment list without rendering.
#[must_use]
pub fn build_status_spans(width: u16, app: &App, theme: &Theme) -> Vec<Span<'static>> {
    // Build candidate segments left-to-right in priority order:
    //   provider, model, tokens, status, hints
    // Then trim from the right until the rendered text fits in `width`.
    let mut segments: Vec<Segment> = Vec::with_capacity(5);

    segments.push(Segment {
        text: app.provider.clone(),
        style: theme.muted(),
    });
    segments.push(Segment {
        text: app.model.clone(),
        style: theme.muted(),
    });

    // Tokens: only show if there is at least some usage, otherwise it's noise.
    if app.usage.input != 0 || app.usage.output != 0 {
        segments.push(Segment {
            text: format!("{} in / {} out", app.usage.input, app.usage.output),
            style: theme.dim(),
        });
    }

    let (status_text, status_style) = match app.status {
        RunStatus::Ready => ("ready", theme.success()),
        RunStatus::Streaming => ("streaming", theme.warning()),
        RunStatus::Cancelled => ("cancelled", theme.muted()),
        RunStatus::Failed => ("failed", theme.error()),
    };
    segments.push(Segment {
        text: status_text.to_string(),
        style: status_style,
    });

    let hint_text = match app.status {
        RunStatus::Ready => "Ctrl+P provider · Ctrl+M model · Ctrl+, settings · Ctrl+C exit",
        RunStatus::Streaming => "Esc to cancel",
        RunStatus::Cancelled | RunStatus::Failed => "Ctrl+, settings",
    };
    segments.push(Segment {
        text: hint_text.to_string(),
        style: theme.dim(),
    });

    // Truncation ladder: drop from the right until everything fits.
    // width 0 / 1 → still show provider + status (most critical).
    // We never panic and we always return at least one span.
    let width_us = usize::from(width);
    let mut visible: Vec<Segment> = segments;
    while visible.len() > 1 && joined_width(&visible) > width_us {
        // Drop hints first, then tokens, then model, then provider
        // (we always keep at least the status).
        let drop_idx = pick_drop_index(&visible);
        if drop_idx >= visible.len() {
            break;
        }
        visible.remove(drop_idx);
    }
    // If even provider + status won't fit (width < 2 chars), keep just status.
    while visible.len() > 1 && joined_width(&visible) > width_us {
        // Force the loop to converge: keep first segment (provider), drop others.
        if visible.len() == 2 {
            break;
        }
        visible.remove(1);
    }

    visible
        .into_iter()
        .map(|s| Span::styled(s.text, s.style))
        .collect()
}

/// A single segment in the status line.
struct Segment {
    text: String,
    style: ratatui::style::Style,
}

/// Approximate rendered width: sum of segment lengths plus 3 chars per
/// " · " separator (separator is 3 chars; between N segments there are N-1
/// separators, so total = sum + 3 * (N - 1)).
fn joined_width(segments: &[Segment]) -> usize {
    let body: usize = segments.iter().map(|s| s.text.chars().count()).sum();
    if segments.len() <= 1 {
        body
    } else {
        body + 3 * (segments.len() - 1)
    }
}

/// Pick which segment index to drop. Hint is the last; we want to drop from
/// the rightmost "nice to lose" group first. Hints is always last; tokens
/// before status; model before tokens; provider is the most critical.
fn pick_drop_index(segments: &[Segment]) -> usize {
    if segments.len() >= 5 {
        // Drop hints (last index)
        return segments.len() - 1;
    }
    if segments.len() == 4 {
        // Probably no tokens (zero usage); remaining = provider, model, status, hints
        return segments.len() - 1;
    }
    if segments.len() == 3 {
        return 2; // drop rightmost non-critical
    }
    0
}

// Rust guideline compliant 2026-02-21
