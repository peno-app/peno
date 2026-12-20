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
    /// The provider finished its session-independent handshake (ACP
    /// `initialize`); the caller may now open or load a session.
    ProviderReady,
    /// The turn ended.
    TurnFinished(TurnFinished),
}
