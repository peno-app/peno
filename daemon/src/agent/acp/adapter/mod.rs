//! ACP stdout frames -> provider-neutral [`AgentEvent`]s.

use std::collections::HashMap;

use serde_json::Value;

use super::protocol;
use crate::agent::events::{AgentEvent, PermissionMode};
use crate::agent::provider::SessionAdapter;

mod antigravity;
mod codebuddy;
mod command_code;
mod opencode;
mod permission;
mod question;
mod response;
mod update;
mod usage;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpFlavor {
    Qoder,
    CodeBuddy,
    Antigravity,
    CommandCode,
    OpenCode,
    Dsh,
    Fx,
}

impl AcpFlavor {
    pub fn label(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Qoder",
            AcpFlavor::CodeBuddy => "CodeBuddy",
            AcpFlavor::Antigravity => "Antigravity",
            AcpFlavor::CommandCode => "Command Code",
            AcpFlavor::OpenCode => "OpenCode",
            AcpFlavor::Dsh => "DeepSeek Harness",
            AcpFlavor::Fx => "fx",
        }
    }

    fn login_hint(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Run `qodercli login` in your terminal first",
            AcpFlavor::CodeBuddy => "Run `codebuddy` in your terminal and sign in first",
            AcpFlavor::Antigravity => "Run `agy login` in your terminal first",
            AcpFlavor::CommandCode => "Run `command-code login` in your terminal first",
            AcpFlavor::OpenCode => "Run `opencode auth login` in your terminal first",
            AcpFlavor::Dsh => "Run `dsh web` or set DEEPSEEK_API_KEY first",
            AcpFlavor::Fx => "Run `fx login` in your terminal first",
        }
    }

    pub(super) fn is_auth_error(self, message: &str) -> bool {
        if self == AcpFlavor::Fx {
            let lower = message.to_lowercase();
            if lower.contains("sign-in")
                || lower.contains("credential")
                || lower.contains("api key")
                || lower.contains("not signed in")
            {
                return true;
            }
        }
        if self == AcpFlavor::Dsh {
            let lower = message.to_lowercase();
            if lower.contains("no api key for provider route")
                || lower.contains("deepseek_api_key")
                || (lower.contains("api key") && lower.contains("missing"))
                || lower.contains("invalid api key")
                || lower.contains("not signed in")
            {
                return true;
            }
        }
        super::parse::is_auth_error(message)
    }

    /// Command Code reports `inputTokens` as the full prompt (cached tokens
    /// included); the app's `Usage` keeps uncached input separate.
    pub(super) fn input_includes_cached_tokens(self) -> bool {
        matches!(self, AcpFlavor::CommandCode)
    }

    pub(super) fn error_text(self, message: &str) -> String {
        if self != AcpFlavor::Dsh {
            return message.to_owned();
        }
        let mut detail = message.trim();
        for prefix in ["Internal error:", "turn failed:", "Invalid params:"] {
            if let Some(rest) = detail.strip_prefix(prefix) {
                detail = rest.trim();
            }
        }
        detail.to_owned()
    }
}

/// ACP has no explicit block-end frame; a text or thought block ends when the
/// next block type, key or tool call arrives. Remember the open block so the
/// finalize event carries its full text.
#[derive(Debug)]
pub(super) struct OpenBlock {
    key: String,
    text: String,
}

/// Stateful decoder for one ACP session process.
#[derive(Debug)]
pub struct AcpAdapter {
    flavor: AcpFlavor,
    /// `session/load` replays old history as session updates; the app already
    /// paints history from the transcript, so those updates are ignored until
    /// the load response arrives.
    loading_history: bool,
    /// Session id requested through `session/load`; Qoder omits `sessionId`
    /// from the load response, so remember it to finish the handshake.
    resumed_session_id: Option<String>,
    open_text: Option<OpenBlock>,
    open_thinking: Option<OpenBlock>,
    /// Incremented whenever a tool call or a new turn separates assistant text
    /// blocks, so a provider reusing (or omitting) `messageId` cannot merge a
    /// final reply into the preamble that appeared before the tools.
    block_epoch: u64,
    /// Method id sent right after `initialize`; session open waits for its
    /// response instead of firing on `initialize`.
    auth_method: Option<String>,
    /// Provider dialect mapping raw ACP mode ids to neutral permission modes.
    from_agent_mode: Option<fn(&str) -> Option<PermissionMode>>,
    /// Latest context window size from `usage_update` (Command Code reports
    /// it there instead of the model catalog).
    context_window: Option<u64>,
    /// OpenCode emits `tool_call` with empty `rawInput` and sends the real
    /// arguments in a later `tool_call_update`; hold the call until then.
    pending_tools: HashMap<String, Value>,
    /// Latest non-empty raw input per tool call, used when a permission
    /// request repeats the call without `rawInput`.
    tool_inputs: HashMap<String, Value>,
    /// Usage snapshot from `usage_update` for the running turn (OpenCode, fx).
    turn_usage: Option<usage::TurnUsage>,
}

impl AcpAdapter {
    pub fn new(flavor: AcpFlavor, resume: bool) -> Self {
        Self {
            flavor,
            loading_history: resume,
            resumed_session_id: None,
            open_text: None,
            open_thinking: None,
            block_epoch: 0,
            auth_method: None,
            from_agent_mode: None,
            context_window: None,
            pending_tools: HashMap::new(),
            tool_inputs: HashMap::new(),
            turn_usage: None,
        }
    }

    /// Adapter for a process that resumes `resume` when present.
    pub fn for_resume(flavor: AcpFlavor, resume: Option<&str>) -> Self {
        let mut adapter = Self::new(flavor, resume.is_some());
        adapter.resumed_session_id = resume.map(str::to_owned);
        adapter
    }

    /// Provider sends `authenticate` after `initialize` and waits for it before
    /// opening the session (ACP servers that require credentials first).
    pub fn with_auth(mut self, method: &str) -> Self {
        self.auth_method = Some(method.to_owned());
        self
    }

    /// Provider-quirk tool extraction and input normalization.
    pub(super) fn tool_fields(&self, tool_call: &Value) -> (String, Value) {
        match self.flavor {
            AcpFlavor::OpenCode => opencode::tool_fields(tool_call),
            AcpFlavor::Fx => {
                let (name, input) = self.tool_fields_default(tool_call);
                crate::agent::fx::tools::normalize_tool_fields(&name, input)
            }
            _ => self.tool_fields_default(tool_call),
        }
    }

    /// Map raw ACP permission-mode ids from the provider dialect into neutral
    /// modes. Without a mapping, mode metadata is ignored (Antigravity keeps
    /// its host-enforced Full access behavior).
    pub fn with_permission_modes(mut self, from_agent: fn(&str) -> Option<PermissionMode>) -> Self {
        self.from_agent_mode = Some(from_agent);
        self
    }
}

impl SessionAdapter for AcpAdapter {
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            // Qoder prints plain-text cleanup lines when shutting down.
            return Vec::new();
        };
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            return match method {
                "session/update" => self.handle_update(value.get("params").unwrap_or(&Value::Null)),
                "session/request_permission" => self.handle_permission_request(&value),
                "elicitation/create"
                    if matches!(
                        self.flavor,
                        AcpFlavor::Qoder | AcpFlavor::Antigravity | AcpFlavor::OpenCode
                    ) =>
                {
                    self.handle_elicitation_create(&value)
                }
                "_codebuddy.ai/question" if self.flavor == AcpFlavor::CodeBuddy => {
                    self.handle_codebuddy_question(&value)
                }
                _ => Vec::new(),
            };
        }
        if value.get("id").is_some() {
            return self.handle_response(&value);
        }
        Vec::new()
    }
}
