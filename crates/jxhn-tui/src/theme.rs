//! Semantic color palette and style definitions.

use ratatui::style::{Color, Modifier, Style};

/// Ante-inspired dark violet theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    // Backgrounds
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    // Text
    pub text: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    // Accents
    pub accent: Color,
    pub accent_dim: Color,
    // Semantic
    pub user: Color,
    pub assistant: Color,
    pub reasoning: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub tool: Color,
    pub border: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::ante()
    }
}

impl Theme {
    /// The Ante-inspired dark violet theme.
    #[must_use]
    pub fn ante() -> Self {
        Self {
            background: Color::from_u32(0x1a1025),  // Deep violet
            surface: Color::from_u32(0x221230),     // Slightly lighter
            surface_alt: Color::from_u32(0x2d1a3d), // Borders
            text: Color::from_u32(0xe0d0e8),        // Soft violet-white
            text_muted: Color::from_u32(0x7a6a8a),  // Muted violet-gray
            text_dim: Color::from_u32(0x5a4a6a),    // Very dim
            accent: Color::from_u32(0xf0a030),      // Gold/Orange
            accent_dim: Color::from_u32(0xc07820),  // Darker gold
            user: Color::from_u32(0xf0a030),        // Gold for user
            assistant: Color::from_u32(0xc0b0d0),   // Light violet for assistant
            reasoning: Color::from_u32(0x9a70d0),   // Purple for reasoning
            success: Color::from_u32(0x50c878),     // Mint green
            warning: Color::from_u32(0xf0a030),     // Gold
            error: Color::from_u32(0xff5a5a),       // Soft red
            tool: Color::from_u32(0xf0a030),        // Gold for tools
            border: Color::from_u32(0x3a2a4a),      // Subtle violet border
        }
    }
}

/// Style builders using the theme.
impl Theme {
    /// Base text style.
    #[must_use]
    pub fn text(&self) -> Style {
        Style::default().fg(self.text)
    }

    /// Muted text style.
    #[must_use]
    pub fn muted(&self) -> Style {
        Style::default().fg(self.text_muted)
    }

    /// Dim text style.
    #[must_use]
    pub fn dim(&self) -> Style {
        Style::default().fg(self.text_dim)
    }

    /// Bold accent text.
    #[must_use]
    pub fn accent(&self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    /// User message prefix style.
    #[must_use]
    pub fn user_prefix(&self) -> Style {
        Style::default().fg(self.user).add_modifier(Modifier::BOLD)
    }

    /// Assistant message prefix style.
    #[must_use]
    pub fn assistant_prefix(&self) -> Style {
        Style::default()
            .fg(self.assistant)
            .add_modifier(Modifier::BOLD)
    }

    /// User content text.
    #[must_use]
    pub fn user_text(&self) -> Style {
        Style::default().fg(self.user)
    }

    /// Assistant content text.
    #[must_use]
    pub fn assistant_text(&self) -> Style {
        Style::default().fg(self.assistant)
    }

    /// Reasoning text style.
    #[must_use]
    pub fn reasoning(&self) -> Style {
        Style::default()
            .fg(self.reasoning)
            .add_modifier(Modifier::ITALIC)
    }

    /// Panel block style.
    #[must_use]
    pub fn panel(&self) -> Style {
        Style::default().fg(self.border)
    }

    /// Active/selected border.
    #[must_use]
    pub fn panel_active(&self) -> Style {
        Style::default().fg(self.accent)
    }

    /// Success indicator style.
    #[must_use]
    pub fn success(&self) -> Style {
        Style::default().fg(self.success)
    }

    /// Warning indicator style.
    #[must_use]
    pub fn warning(&self) -> Style {
        Style::default().fg(self.warning)
    }

    /// Error indicator style.
    #[must_use]
    pub fn error(&self) -> Style {
        Style::default().fg(self.error)
    }

    /// Tool-related style.
    #[must_use]
    pub fn tool(&self) -> Style {
        Style::default().fg(self.tool)
    }

    /// Streaming cursor blink style.
    #[must_use]
    pub fn cursor(&self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::REVERSED)
    }

    /// Selected item in a list.
    #[must_use]
    pub fn selected(&self) -> Style {
        Style::default()
            .fg(self.background)
            .bg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    /// Composer border style.
    #[must_use]
    pub fn composer_border(&self) -> Style {
        Style::default().fg(self.accent)
    }

    /// User card border style.
    #[must_use]
    pub fn card_user(&self) -> Style {
        Style::default().fg(self.user)
    }

    /// Assistant card border style.
    #[must_use]
    pub fn card_assistant(&self) -> Style {
        Style::default().fg(self.assistant)
    }

    /// Slash command preview style.
    #[must_use]
    pub fn slash_preview(&self) -> Style {
        Style::default().fg(self.text_muted)
    }

    /// Status bar style.
    #[must_use]
    pub fn status(&self) -> Style {
        Style::default().fg(self.text_dim)
    }

    /// Header accent style.
    #[must_use]
    pub fn header_accent(&self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::BOLD)
    }
}

// Rust guideline compliant 2026-02-21
