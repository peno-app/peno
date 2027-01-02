//! Provider-neutral events.
//!
//! Each provider adapter (see `claude::adapter`) decodes its own wire protocol
//! into [`AgentEvent`]s. The generic [`Reducer`](super::reducer::Reducer) and
//! everything above it (state, UI) only ever see these events.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::reducer::NoticeTone;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageAttachment {
    pub name: String,
    pub mime: String,
    pub kind: AttachmentKind,
    pub size: u64,
    /// Bounded JPEG generated during history loading, never a file path.
    pub thumbnail: Option<String>,
    /// Local image path (or cached pasted-image path) for the thumbnail.
    pub preview: Option<String>,
}

/// An image returned by a tool (image read, screenshot, MCP result, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolImage {
    pub mime: String,
    /// Base64 payload without a `data:` prefix.
    pub data: String,
}

impl ToolImage {
    pub fn new(mime: impl Into<String>, data: impl Into<String>) -> Self {
        let mime = mime.into();
        let mime = if mime.trim().is_empty() {
            "image/png".to_owned()
        } else {
            mime
        };
        Self {
            mime,
            data: data.into(),
        }
    }

    /// A `data:` URI the UI can render directly.
    pub fn data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }

    /// Decoded byte size, estimated from the base64 length.
    pub fn byte_len(&self) -> u64 {
        let len = self.data.trim_end_matches('=').len() as u64;
        len * 3 / 4
    }
}

/// Parse one provider content block that carries an inline base64 image.
/// Handles Anthropic's `{"type":"image","source":{"type":"base64","media_type":...}}`
/// shape and the flat `{"type":"image","mimeType":...,"data":...}` shape used
/// by ACP, Pi and MCP results.
pub fn tool_image_of(block: &Value) -> Option<ToolImage> {
    let kind = block.get("type").and_then(Value::as_str)?;
    if matches!(
        kind,
        "input_image" | "inputImage" | "image_url" | "imageUrl"
    ) {
        let url = block
            .get("image_url")
            .or_else(|| block.get("imageUrl"))
            .and_then(|value| match value {
                Value::String(url) => Some(url.as_str()),
                Value::Object(map) => map.get("url").and_then(Value::as_str),
                _ => None,
            })?;
        return tool_image_from_data_uri(url);
    }
    if kind != "image" {
        return None;
    }
    let source = block.get("source");
    let data = source
        .and_then(|source| source.get("data"))
        .or_else(|| block.get("data"))
        .and_then(Value::as_str)
        .filter(|data| !data.is_empty())?;
    let mime = source
        .and_then(|source| {
            source
                .get("media_type")
                .or_else(|| source.get("mimeType"))
                .and_then(Value::as_str)
        })
        .or_else(|| {
            block
                .get("mimeType")
                .or_else(|| block.get("media_type"))
                .and_then(Value::as_str)
        })
        .unwrap_or("image/png");
    Some(ToolImage::new(mime, data))
}

/// Collect inline images from an array of content blocks.
pub fn tool_images_of(blocks: &[Value]) -> Vec<ToolImage> {
    blocks.iter().filter_map(tool_image_of).collect()
}

/// Some providers (CodeBuddy's ViewImage) wrap their tool result as a JSON
/// array string containing `image_url` data URIs and text blocks. Split that
/// into display text and images so base64 payloads never render as output.
pub fn split_embedded_content(text: &str) -> (String, Vec<ToolImage>) {
    let trimmed = text.trim();
    if !trimmed.starts_with('[') {
        return (text.to_owned(), Vec::new());
    }
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(trimmed) else {
        return (text.to_owned(), Vec::new());
    };
    let images: Vec<ToolImage> = items.iter().filter_map(tool_image_of).collect();
    if images.is_empty() {
        return (text.to_owned(), Vec::new());
    }
    let mut parts = Vec::new();
    for item in &items {
        if tool_image_of(item).is_some() {
            continue;
        }
        if let Some(part) = item
            .get("text")
            .and_then(Value::as_str)
            .or_else(|| item.as_str())
            .filter(|part| !part.is_empty())
        {
            parts.push(part.to_owned());
        }
    }
    (parts.join("\n"), images)
}

/// Parse a base64 `data:image/...;base64,...` URI into a [`ToolImage`].
pub fn tool_image_from_data_uri(uri: &str) -> Option<ToolImage> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    if data.is_empty() || !mime.starts_with("image/") {
        return None;
    }
    Some(ToolImage::new(mime, data))
}

/// A file extension for an image MIME type.
pub fn image_extension(mime: &str) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/heic" => "heic",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        _ => "png",
    }
}

/// A history image as a timeline attachment (rendered from its data URI).
pub fn image_attachment(index: usize, image: &ToolImage) -> MessageAttachment {
    MessageAttachment {
        name: format!("image-{}.{}", index + 1, image_extension(&image.mime)),
        mime: image.mime.clone(),
        kind: AttachmentKind::Image,
        size: image.byte_len(),
        thumbnail: None,
        preview: Some(image.data_uri()),
    }
}

/// Whether a provider-reported entry is a command or a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlashCommandKind {
    #[default]
    Command,
    Skill,
}

/// A slash command or skill advertised by a provider (or a local composer command).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub kind: SlashCommandKind,
}

/// One selectable reasoning/thinking effort level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffortOption {
    /// Wire value sent to the provider (`low`, `high`, `off`, `enabled`, ...).
    #[serde(default)]
    pub id: String,
    /// Display name reported by the provider (may be localized again in the UI).
    #[serde(default)]
    pub label: String,
}

/// The reasoning effort choices of a session and the active one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EffortState {
    pub options: Vec<EffortOption>,
    /// The selected wire value; `None` means the provider/model default.
    pub selected: Option<String>,
    /// Whether a `Default` (leave the provider/model default in charge) choice
    /// is offered alongside the options.
    pub allow_default: bool,
    /// ACP `configOptions` id that owns the effort select (e.g.
    /// `reasoning_effort`, `thought_level`, `effortLevel`).
    pub config_id: Option<String>,
}

impl EffortState {
    pub fn supports(&self, id: &str) -> bool {
        self.options.iter().any(|option| option.id == id)
    }
}

/// A model offered by a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Id passed to the provider when switching (Claude alias/value, Pi model id).
    #[serde(default)]
    pub id: String,
    /// Provider name for providers that address models as `(provider, id)` (Pi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Resolved model id reported by the provider for this entry (Claude).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<String>,
    /// Context window in tokens, when the provider reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Credit usage multiplier reported by subscription providers (e.g. Qoder's
    /// `0.30x Credit`, CodeBuddy's `x0.29 credits`), normalized as `0.30x`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit_multiplier: Option<String>,
    /// Reasoning effort levels this model supports (Codex's
    /// `supportedReasoningEfforts`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasoning_efforts: Vec<EffortOption>,
    /// The model's default reasoning effort, when it reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    /// Whether the provider reports this as its default model for new sessions.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_default: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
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
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
        }
    }

    /// Stable identifier for keys and selection comparisons.
    pub fn key(&self) -> String {
        match &self.provider {
            Some(provider) => format!("{provider}/{}", self.id),
            None => self.id.clone(),
        }
    }

    /// Whether `self` (an observed or current model) refers to `option`.
    pub fn same_model(&self, option: &ModelInfo) -> bool {
        if self.key() == option.key() || self.id == option.id {
            return true;
        }
        match (&self.provider, &option.provider) {
            (None, None) => option.resolved.as_deref() == Some(self.id.as_str()),
            _ => false,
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
    /// Context tokens reported separately from per-call usage (OpenCode's
    /// `usage_update.used` covers the whole context, not just one request).
    pub context_tokens: Option<u64>,
}

/// One selectable option on a tool permission request (ACP) or question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
    /// Optional explanatory text shown under the option label.
    #[serde(default)]
    pub description: Option<String>,
}

/// One question in a provider-neutral question prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionPrompt {
    /// Key the provider expects in the response (schema property or question id).
    pub key: String,
    pub question: String,
    /// Optional short header shown above the question.
    #[serde(default)]
    pub header: Option<String>,
    pub options: Vec<PermissionOption>,
    #[serde(default)]
    pub multi_select: bool,
}

/// Provider-neutral session permission mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    /// Ask the user before tools that need approval.
    Ask,
    /// Automatically accept file edits; other actions still follow approval rules.
    AcceptEdits,
    /// Let the agent review and auto-approve safe actions.
    Auto,
    /// Run tools without asking for approval.
    FullAccess,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionMode::Ask => "ask",
            PermissionMode::AcceptEdits => "accept-edits",
            PermissionMode::Auto => "auto",
            PermissionMode::FullAccess => "full-access",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "ask" => Some(PermissionMode::Ask),
            "accept-edits" => Some(PermissionMode::AcceptEdits),
            "auto" => Some(PermissionMode::Auto),
            "full-access" => Some(PermissionMode::FullAccess),
            _ => None,
        }
    }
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
    UserMessage {
        text: String,
        attachments: Vec<MessageAttachment>,
    },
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
        /// Provider-suggested permission updates to apply when the user allows
        /// for the session (Claude `permission_suggestions`); empty otherwise.
        permission_suggestions: Vec<Value>,
    },
    /// The provider asks the user one or more multiple-choice questions.
    QuestionRequest {
        request_id: String,
        /// Raw JSON-RPC id echoed back by the provider's question protocol.
        raw_id: Option<Value>,
        tool_name: String,
        input: Value,
        description: Option<String>,
        tool_use_id: Option<String>,
        questions: Vec<QuestionPrompt>,
        /// Whether the questions arrived inside a `session/request_permission`
        /// prompt (CodeBuddy's AskUserQuestion).
        via_permission: bool,
        /// Fire-and-forget question message (Codex request_user_input_async):
        /// answers go back as a new user message, not a provider response.
        answer_as_message: bool,
    },
    /// A tool finished with a result.
    ToolResult {
        tool_use_id: String,
        content: String,
        /// Inline images returned with the result (screenshots, image reads).
        images: Vec<ToolImage>,
        is_error: bool,
    },
    /// A system notice for the timeline.
    Notice { text: String, tone: NoticeTone },
    /// The provider answered the oldest unanswered model switch; `error` is
    /// set when it kept the previous model.
    ModelSwitchSettled { error: Option<String> },
    /// The provider answered with its model catalog.
    ModelsListed { models: Vec<ModelInfo> },
    /// The provider reported the reasoning effort choices for the current model.
    /// Empty `options` means the current model exposes no effort config option.
    ReasoningEffortsListed {
        config_id: Option<String>,
        options: Vec<EffortOption>,
        selected: Option<String>,
        allow_default: bool,
    },
    /// The provider reported a new active reasoning effort level.
    ReasoningEffortChanged { selected: Option<String> },
    /// The provider reported its permission-mode catalog and active mode (ACP).
    PermissionModesListed {
        config_id: Option<String>,
        modes: Vec<PermissionMode>,
        current: Option<PermissionMode>,
    },
    /// The provider reported a new active permission mode (ACP
    /// `current_mode_update`). `None` means the agent entered a mode this app
    /// does not map.
    PermissionModeChanged { mode: Option<PermissionMode> },
    /// A permission-mode switch request was accepted by the provider.
    PermissionModeRequestSucceeded { request_id: String },
    /// A permission-mode switch request was rejected; `busy` marks a
    /// temporary mid-turn refusal that can be retried after the turn ends.
    PermissionModeRequestFailed {
        request_id: String,
        message: String,
        busy: bool,
    },
    /// The provider answered a mid-turn steer request.
    SteerSettled {
        accepted: bool,
        error: Option<String>,
    },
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

    #[test]
    fn splits_embedded_image_url_content_out_of_tool_text() {
        let raw = r#"[{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}},{"type":"text","text":"seen"}]"#;
        let (text, images) = split_embedded_content(raw);
        assert_eq!(text, "seen");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].data, "AAAA");
        let plain = "not [json]";
        assert_eq!(
            split_embedded_content(plain),
            (plain.to_owned(), Vec::new())
        );
        let image = serde_json::json!({
            "type": "image_url",
            "image_url": { "url": "data:image/png;base64,BBBB" }
        });
        assert_eq!(
            tool_image_of(&image).map(|image| image.data).as_deref(),
            Some("BBBB")
        );
    }

    #[test]
    fn permission_mode_names_round_trip() {
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Auto,
            PermissionMode::FullAccess,
        ] {
            assert_eq!(PermissionMode::from_name(mode.as_str()), Some(mode));
        }
        assert_eq!(PermissionMode::from_name("plan"), None);
    }
}
