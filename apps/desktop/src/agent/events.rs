//! Provider-neutral events.
//!
//! Each provider adapter (see `claude::adapter`) decodes its own wire protocol
//! into [`AgentEvent`]s. The generic [`Reducer`](super::reducer::Reducer) and
//! everything above it (state, UI) only ever see these events.

use serde_json::Value;

use super::reducer::NoticeTone;

/// Token usage for a turn.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
}

impl Usage {
    /// Tokens that make up the conversation context after this turn: the
    /// prompt that was sent (uncached input plus both cache buckets) and the
    /// reasoning/output produced for the reply. Returns `None` when every
    /// counter is zero (providers that do not report usage).
    pub fn context_tokens(&self) -> Option<u64> {
        let total = self
            .input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_input_tokens)
            .saturating_add(self.cache_creation_input_tokens);
        (total > 0).then_some(total)
    }
}

/// The kind of a user-supplied attachment (shared by composer, provider input
/// and timeline rendering).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Text,
    File,
}

/// One attachment handed to a provider when starting a user turn.
#[derive(Debug, Clone, PartialEq)]
pub struct InputAttachment {
    pub name: String,
    pub mime: String,
    pub kind: AttachmentKind,
    /// Path shown to the model / used to read the file (relative to the
    /// workspace when inside it).
    pub path: Option<String>,
    /// Raw bytes for images (base64-encoded by the provider adapter).
    pub data: Option<Vec<u8>>,
}

/// Metadata kept on the user timeline item for rendering attachments.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageAttachment {
    pub name: String,
    pub mime: String,
    pub kind: AttachmentKind,
    pub size: u64,
    /// Local image path (or cached pasted-image path) for the thumbnail.
    pub preview: Option<String>,
}

/// A slash command advertised by a provider (or a local composer command).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
}

/// One selectable reasoning/thinking effort level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortOption {
    /// Wire value sent to the provider (`low`, `high`, `off`, `enabled`, ...).
    pub id: String,
    /// Display name reported by the provider (may be localized again in the UI).
    pub label: String,
}

/// The reasoning effort choices of a session and the active one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EffortState {
    pub options: Vec<EffortOption>,
    /// The selected wire value; `None` means the provider/model default.
    pub selected: Option<String>,
    /// Whether a `Default` (leave the provider/model default in charge) choice
    /// is offered alongside the options.
    pub allow_default: bool,
}

impl EffortState {
    pub fn supports(&self, id: &str) -> bool {
        self.options.iter().any(|option| option.id == id)
    }
}

/// A model offered by a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// Id passed to the provider when switching (Claude alias/value, Pi model id).
    pub id: String,
    /// Provider name for providers that address models as `(provider, id)` (Pi).
    pub provider: Option<String>,
    /// Display name.
    pub name: String,
    /// Resolved model id reported by the provider for this entry (Claude).
    pub resolved: Option<String>,
    /// Context window in tokens, when the provider reports it.
    pub context_window: Option<u64>,
    /// Reasoning effort levels this model supports (Codex's
    /// `supportedReasoningEfforts`).
    pub reasoning_efforts: Vec<EffortOption>,
    /// The model's default reasoning effort, when it reports one.
    pub default_effort: Option<String>,
}

impl ModelInfo {
    /// A model observed in a session event, before any catalog is loaded.
    pub fn from_observed(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            provider: None,
            resolved: None,
            context_window: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
        }
    }

    /// Stable identifier for keys and selection comparisons.
    pub fn key(&self) -> String {
        match &self.provider {
            Some(provider) => format!("{provider}/{}", self.id),
            None => self.id.clone(),
        }
    }
}

/// End of a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnFinished {
    pub subtype: String,
    pub is_error: bool,
    pub result_text: String,
    pub session_id: Option<String>,
    pub total_cost_usd: Option<f64>,
    pub num_turns: Option<u64>,
    pub duration_ms: Option<u64>,
    pub usage: Usage,
    /// Context window of the model that served the turn, when reported with
    /// the turn result (Claude's `modelUsage.*.contextWindow`).
    pub context_window: Option<u64>,
}

/// One selectable option on a tool permission request (ACP).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// A provider-neutral event on the way to the timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// Session metadata (from init frames, message starts, ...).
    SessionStarted {
        session_id: Option<String>,
        model: Option<String>,
        cwd: Option<String>,
    },
    /// A user message to show in the timeline (used by history replay).
    UserMessage { text: String },
    /// A text block started streaming; `key` identifies the open block.
    TextStart { key: String },
    /// Append a text delta to the block `key`.
    TextDelta { key: String, text: String },
    /// A complete text block. `key` continues a streaming block; `None` starts a
    /// new finalized item.
    TextComplete { key: Option<String>, text: String },
    /// A thinking block started streaming.
    ThinkingStart { key: String },
    /// Append a thinking delta to the block `key`.
    ThinkingDelta { key: String, text: String },
    /// A complete thinking block.
    ThinkingComplete { key: Option<String>, text: String },
    /// A tool call with its complete input.
    ToolCall {
        tool_use_id: String,
        name: String,
        input: Value,
    },
    /// The session learned the id of the turn now running (for providers that
    /// address interrupts by turn id, such as Codex).
    TurnStarted { turn_id: String },
    /// The provider asks the user to approve a tool call.
    PermissionRequest {
        request_id: String,
        /// Raw JSON-RPC id when the provider's approval protocol needs the
        /// original id value echoed back (Codex).
        raw_id: Option<Value>,
        tool_name: String,
        input: Value,
        description: Option<String>,
        tool_use_id: Option<String>,
        /// Options offered by the provider (ACP); empty for providers with a
        /// fixed allow/deny protocol.
        options: Vec<PermissionOption>,
    },
    /// A tool finished with a result.
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
    /// A system notice for the timeline.
    Notice { text: String, tone: NoticeTone },
    /// The provider answered with its model catalog.
    ModelsListed { models: Vec<ModelInfo> },
    /// The provider reported the reasoning effort choices for the current model.
    ReasoningEffortsListed {
        options: Vec<EffortOption>,
        selected: Option<String>,
        allow_default: bool,
    },
    /// The provider reported a new active reasoning effort level.
    ReasoningEffortChanged { selected: Option<String> },
    /// The provider advertised its slash commands / skills.
    SlashCommandsListed { commands: Vec<SlashCommand> },
    /// The provider finished its session-independent handshake (ACP
    /// `initialize`); the caller may now open or load a session.
    ProviderReady,
    /// The turn ended.
    TurnFinished(TurnFinished),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_tokens_sums_prompt_and_reply_but_ignores_empty_usage() {
        assert_eq!(Usage::default().context_tokens(), None);
        let usage = Usage {
            input_tokens: 100,
            output_tokens: 25,
            cache_read_input_tokens: 1000,
            cache_creation_input_tokens: 200,
        };
        assert_eq!(usage.context_tokens(), Some(1325));
    }
}
