//! Application state and state transitions.

use crate::model::{
    ActiveModal, ChatMessage, ModelOption, ProviderEntry, RunStatus, SelectorKind, SelectorState,
    SettingsValues, TokenUsage, ToolCall, apply_event,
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
    pub active_modal: ActiveModal,
    pub staged_settings: Option<SettingsValues>,
    pub provider_entries: Vec<ProviderEntry>,
    pub provider_index: usize,
    pub chat_scroll: usize,
    pub user_scrolled: bool,
    pub frame_tick: u64,
    pub running: bool,
    pub slash_selected: Option<usize>,
    pub staged_provider: Option<String>,
    pub staged_model: Option<String>,
    previous_provider: Option<String>,
    previous_model: Option<String>,
    previous_backend_index: Option<usize>,
    previous_tool_panel: Option<bool>,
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
            active_modal: ActiveModal::None,
            staged_settings: None,
            provider_entries: Vec::new(),
            provider_index: 0,
            chat_scroll: 0,
            user_scrolled: false,
            frame_tick: 0,
            running: false,
            slash_selected: None,
            staged_provider: None,
            staged_model: None,
            previous_provider: None,
            previous_model: None,
            previous_backend_index: None,
            previous_tool_panel: None,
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
        // The renderer's `visible_range` clamps the actual position to the bottom,
        // so a large sentinel is safe here.
        if was_streaming && !self.user_scrolled {
            self.chat_scroll = usize::MAX;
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
        self.open_selector_with_current(kind, options, model_options, selected, None);
    }

    /// Open a selector modal with an explicit current-value marker.
    pub fn open_selector_with_current(
        &mut self,
        kind: SelectorKind,
        options: Vec<String>,
        model_options: Vec<ModelOption>,
        selected: usize,
        current_index: Option<usize>,
    ) {
        if options.is_empty() {
            return;
        }
        self.selector = Some(SelectorState {
            kind,
            index: selected.min(options.len().saturating_sub(1)),
            options,
            model_options,
            current_index,
        });
        self.active_modal = ActiveModal::Selector;
    }

    /// Open the configured-provider menu.
    pub fn open_provider_menu(&mut self, entries: Vec<ProviderEntry>, selected: usize) {
        if entries.is_empty() {
            return;
        }
        self.provider_index = selected.min(entries.len().saturating_sub(1));
        self.provider_entries = entries;
        self.active_modal = ActiveModal::ProviderMenu;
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
        self.active_modal = ActiveModal::None;
    }

    /// Move the active modal selection up or down.
    pub fn move_modal_selection(&mut self, down: bool) {
        match self.active_modal {
            ActiveModal::Selector => self.move_selector(down),
            ActiveModal::ProviderMenu => {
                let len = self.provider_entries.len();
                if len != 0 {
                    self.provider_index = if down {
                        (self.provider_index + 1) % len
                    } else {
                        (self.provider_index + len - 1) % len
                    };
                }
            }
            ActiveModal::None => {}
        }
    }

    /// Remember state so a modal can be cancelled without leaking changes.
    pub fn begin_changes(&mut self, backend_index: usize) {
        if self.previous_provider.is_none() {
            self.previous_provider = Some(self.provider.clone());
            self.previous_model = Some(self.model.clone());
            self.previous_backend_index = Some(backend_index);
            self.previous_tool_panel = Some(self.tool_panel);
        }
    }

    /// Stage a provider and model selection without persisting it.
    pub fn stage_provider(
        &mut self,
        provider: &ProviderEntry,
        model: String,
        previous_backend_index: usize,
    ) {
        self.begin_changes(previous_backend_index);
        self.provider = provider.display_name.clone();
        self.model = model.clone();
        self.staged_provider = Some(provider.id.clone());
        self.staged_model = Some(model);
        self.active_modal = ActiveModal::None;
    }

    /// Stage a model selection without persisting it.
    pub fn stage_model(
        &mut self,
        provider_id: String,
        provider: String,
        model: String,
        previous_backend_index: usize,
    ) {
        self.begin_changes(previous_backend_index);
        self.provider = provider;
        self.model = model.clone();
        self.staged_provider = Some(provider_id);
        self.staged_model = Some(model);
        self.active_modal = ActiveModal::None;
        self.selector = None;
    }

    /// Stage settings without persisting them.
    pub fn stage_settings(&mut self, values: SettingsValues, backend_index: usize) {
        self.begin_changes(backend_index);
        self.tool_panel = values.show_tool_panel;
        self.staged_settings = Some(values);
        self.active_modal = ActiveModal::None;
        self.selector = None;
    }

    /// Cycle the currently-selected settings field through its allowed values.
    /// The settings modal stays open so the user can keep editing.
    pub fn cycle_settings_field(
        &mut self,
        field: crate::model::SettingsField,
        backend_index: usize,
    ) {
        let mut values = self
            .staged_settings
            .unwrap_or(crate::model::SettingsValues {
                show_tool_panel: self.tool_panel,
                max_turns: 10,
                tool_calls: true,
                timeout: 30,
            });
        values.cycle(field);
        self.begin_changes(backend_index);
        self.tool_panel = values.show_tool_panel;
        self.staged_settings = Some(values);
    }

    /// Persist all staged modal changes.
    pub fn apply_changes(
        &mut self,
        config: &mut jxhn_storage::Config,
        config_path: &std::path::Path,
    ) -> anyhow::Result<()> {
        let mut next = config.clone();
        if let Some(provider) = &self.staged_provider {
            next.selected_provider.clone_from(provider);
        }
        if let Some(model) = &self.staged_model {
            next.selected_model.clone_from(model);
        }
        if let Some(settings) = self.staged_settings {
            next.ui.show_tool_panel = settings.show_tool_panel;
            next.agent.max_turns = settings.max_turns;
            next.agent.max_tool_calls = if settings.tool_calls {
                next.agent.max_tool_calls.max(1)
            } else {
                0
            };
            next.agent.tool_timeout_seconds = settings.timeout;
        }
        next.save(config_path)?;
        *config = next;
        self.staged_provider = None;
        self.staged_model = None;
        self.staged_settings = None;
        self.clear_change_snapshot();
        Ok(())
    }

    /// Discard staged changes and return the backend index to restore.
    pub fn cancel_changes(&mut self) -> Option<usize> {
        if let Some(provider) = self.previous_provider.take() {
            self.provider = provider;
        }
        if let Some(model) = self.previous_model.take() {
            self.model = model;
        }
        if let Some(tool_panel) = self.previous_tool_panel.take() {
            self.tool_panel = tool_panel;
        }
        self.staged_provider = None;
        self.staged_model = None;
        self.staged_settings = None;
        self.selector = None;
        self.provider_entries.clear();
        self.active_modal = ActiveModal::None;
        self.previous_backend_index.take()
    }

    fn clear_change_snapshot(&mut self) {
        self.previous_provider = None;
        self.previous_model = None;
        self.previous_backend_index = None;
        self.previous_tool_panel = None;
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

    /// Scroll chat up. Any manual up-scroll is a "user scrolled" event.
    pub fn scroll_up(&mut self, amount: usize) {
        self.user_scrolled = true;
        let total = self.estimated_chat_lines();
        let max_scroll = total.saturating_sub(1);
        let current = if self.chat_scroll == usize::MAX {
            max_scroll
        } else {
            self.chat_scroll.min(max_scroll)
        };
        self.chat_scroll = current.saturating_sub(amount);
    }

    /// Scroll chat down. The renderer pins to the bottom via its clamp,
    /// so we just bump the offset and keep manual-scroll mode engaged.
    pub fn scroll_down(&mut self, amount: usize) {
        let total = self.estimated_chat_lines();
        let max_scroll = total.saturating_sub(1);
        let current = if self.chat_scroll == usize::MAX {
            max_scroll
        } else {
            self.chat_scroll.min(max_scroll)
        };
        self.chat_scroll = current.saturating_add(amount).min(max_scroll);
        self.user_scrolled = true;
    }

    /// Estimate chat rows from message content for keyboard scrolling.
    #[must_use]
    pub fn estimated_chat_lines(&self) -> usize {
        self.messages
            .iter()
            .map(|message| {
                message.content.lines().count()
                    + message
                        .reasoning
                        .as_deref()
                        .map_or(0, |reasoning| reasoning.lines().count())
                    + 1
            })
            .sum()
    }

    /// Scroll to bottom. Always resumes follow-mode.
    pub fn scroll_to_bottom(&mut self) {
        // Sentinel: the renderer's `visible_range` clamps to the actual
        // bottom, regardless of total line count.
        self.chat_scroll = usize::MAX;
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

pub const SPINNER: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];

#[must_use]
pub fn spinner_frame(tick: u64) -> char {
    SPINNER[(tick as usize) % SPINNER.len()]
}

// Rust guideline compliant 2026-02-21
