//! Application state and state transitions.

use crate::model::{
    ChatMessage, ModelOption, RunStatus, SelectorKind, SelectorState, TokenUsage, ToolCall,
    apply_event,
};
use jxhn_core::AgentEvent;

/// Main application state.
#[derive(Clone, Debug)]
pub struct App {
    pub messages: Vec<ChatMessage>,
    pub input: String,
    pub provider: String,
    pub model: String,
    pub tools: Vec<ToolCall>,
    pub usage: TokenUsage,
    pub status: RunStatus,
    pub tool_panel: bool,
    pub selector: Option<SelectorState>,
    pub chat_scroll: usize,
    pub user_scrolled: bool,
    pub frame_tick: u64,
    pub running: bool,
    pub slash_selected: Option<usize>,
}

impl App {
    /// Create a new App with the given provider and model.
    #[must_use]
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            messages: Vec::new(),
            input: String::new(),
            tools: Vec::new(),
            usage: TokenUsage::default(),
            status: RunStatus::Ready,
            tool_panel: true,
            selector: None,
            chat_scroll: 0,
            user_scrolled: false,
            frame_tick: 0,
            running: false,
            slash_selected: None,
        }
    }

    /// Apply an incoming agent event.
    pub fn apply(&mut self, event: AgentEvent) {
        let was_streaming = matches!(self.status, RunStatus::Streaming);
        apply_event(
            &mut self.messages,
            &mut self.tools,
            &mut self.usage,
            &mut self.status,
            event,
        );
        self.running = matches!(self.status, RunStatus::Streaming);

        // Auto-scroll if we were already streaming and user hasn't manually scrolled.
        if was_streaming && !self.user_scrolled {
            self.chat_scroll = self.messages.len().saturating_sub(1);
        }
    }

    /// Open a selector modal.
    pub fn open_selector(
        &mut self,
        kind: SelectorKind,
        options: Vec<String>,
        model_options: Vec<ModelOption>,
        selected: usize,
    ) {
        if options.is_empty() {
            return;
        }
        self.selector = Some(SelectorState {
            kind,
            index: selected.min(options.len().saturating_sub(1)),
            options,
            model_options,
        });
    }

    /// Move selector up or down.
    pub fn move_selector(&mut self, down: bool) {
        if let Some(ref mut sel) = self.selector {
            let len = sel.options.len();
            if len == 0 {
                return;
            }
            sel.index = if down {
                (sel.index + 1) % len
            } else {
                (sel.index + len - 1) % len
            };
        }
    }

    /// Close the current selector.
    pub fn close_selector(&mut self) {
        self.selector = None;
    }

    /// Build the agent request from current state.
    #[must_use]
    pub fn request(&self) -> jxhn_core::AgentRequest {
        jxhn_core::AgentRequest {
            model: self.model.clone(),
            messages: self
                .messages
                .iter()
                .map(|msg| jxhn_core::Message {
                    role: msg.role,
                    content: msg.content.clone(),
                })
                .collect(),
        }
    }

    /// Increment frame tick for animations.
    pub fn tick(&mut self) {
        self.frame_tick = self.frame_tick.wrapping_add(1);
    }

    /// Scroll chat up.
    pub fn scroll_up(&mut self, amount: usize) {
        if self.chat_scroll > 0 {
            self.chat_scroll = self.chat_scroll.saturating_sub(amount);
            self.user_scrolled = true;
        }
    }

    /// Scroll chat down.
    pub fn scroll_down(&mut self, amount: usize) {
        let max = self.messages.len().saturating_sub(1);
        if self.chat_scroll < max {
            self.chat_scroll = (self.chat_scroll + amount).min(max);
        } else {
            self.user_scrolled = false;
        }
    }

    /// Scroll to bottom.
    pub fn scroll_to_bottom(&mut self) {
        self.chat_scroll = self.messages.len().saturating_sub(1);
        self.user_scrolled = false;
    }

    /// Move slash selection up or down.
    pub fn move_slash_selection(&mut self, down: bool) {
        let matches = self.slash_matches();
        if matches.is_empty() {
            return;
        }
        let max = matches.len().saturating_sub(1);
        self.slash_selected = Some(match self.slash_selected {
            None => {
                if down {
                    0
                } else {
                    max
                }
            }
            Some(i) => {
                if down {
                    (i + 1).min(max)
                } else {
                    i.saturating_sub(1)
                }
            }
        });
    }

    /// Apply the currently selected slash command.
    #[must_use]
    pub fn apply_slash_selection(&mut self) -> bool {
        if let Some(idx) = self.slash_selected {
            let matches = self.slash_matches();
            if let Some(cmd) = matches.get(idx).map(|(name, _)| (*name).to_string()) {
                self.input = cmd;
                self.slash_selected = None;
                return true;
            }
        }
        false
    }

    /// Get matching slash commands for current input.
    #[must_use]
    pub fn slash_matches(&self) -> Vec<&'static (&'static str, &'static str)> {
        let Some(cmd) = self.input.strip_prefix('/') else {
            return Vec::new();
        };
        SLASH_COMMANDS
            .iter()
            .filter(|(name, _)| name.strip_prefix('/').unwrap_or("").starts_with(cmd))
            .collect()
    }

    /// Reset slash selection when input changes.
    pub fn reset_slash_selection(&mut self) {
        self.slash_selected = None;
    }
}

/// Known slash commands.
const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/help", "Show available commands"),
    ("/clear", "Clear conversation history"),
    ("/model", "Switch model"),
    ("/provider", "Switch provider"),
    ("/compact", "Summarize conversation history"),
    ("/exit", "Exit the application"),
];

#[allow(dead_code)]
pub const SPINNER: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];

#[allow(dead_code)]
#[must_use]
pub fn spinner_frame(tick: u64) -> char {
    SPINNER[(tick as usize) % SPINNER.len()]
}

// Rust guideline compliant 2026-02-21
