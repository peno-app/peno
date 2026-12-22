//! Session v1 messages. Serialized only inside the authenticated Noise transport.
use serde::{Deserialize, Serialize};

pub const MAX_PROMPT_BYTES: usize = 16 * 1024;
pub const MAX_FRAME_BYTES: usize = 60 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub id: u64,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    List {},
    Open { session: u64 },
    New {
        #[serde(default)]
        agent: Option<String>,
    },
    Send { session: u64, text: String },
    Stop { session: u64 },
    Respond {
        session: u64,
        request_id: String,
        decision: Decision,
    },
    History { session: u64, before: u64 },
    Rename { session: u64, title: String },
    Delete { session: u64 },
    Pin { session: u64, pinned: bool },
    Archive { session: u64, archived: bool },
    SetModel {
        session: u64,
        id: String,
        #[serde(default)]
        provider: Option<String>,
    },
    SetEffort {
        session: u64,
        #[serde(default)]
        effort: Option<String>,
    },
    SetPermissionMode { session: u64, mode: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    /// Zero for an unsolicited change to the current view.
    pub reply: u64,
    pub view: View,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum View {
    Sessions {
        workspace: String,
        agent: Option<String>,
        agents: Vec<AgentOption>,
        sessions: Vec<Session>,
        truncated: bool,
        capabilities: Capabilities,
    },
    Conversation {
        session: Session,
        messages: Vec<Message>,
        interaction: Option<Interaction>,
        queued: Vec<String>,
        controls: SessionControls,
        has_more: bool,
        truncated: bool,
        capabilities: Capabilities,
    },
    History {
        session: u64,
        messages: Vec<Message>,
        has_more: bool,
        truncated: bool,
    },
    Error {
        reason: Problem,
    },
}

/// Host capabilities the phone may rely on. Flags not set leave the matching
/// action disabled in the client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub stop: bool,
    pub approvals: bool,
    pub allow_always: bool,
    pub queue: bool,
    pub controls: bool,
    pub manage: bool,
}

/// A host-side prompt that the phone may resolve.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Interaction {
    Approval {
        request_id: String,
        tool: String,
        summary: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    AllowOnce,
    AllowAlways,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: u64,
    pub title: String,
    pub agent: String,
    pub status: Status,
    pub writable: bool,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionControls {
    pub model: Option<ModelOption>,
    pub models: Vec<ModelOption>,
    pub effort: Option<String>,
    pub effort_options: Vec<EffortOption>,
    pub allow_default_effort: bool,
    pub permission_mode: String,
    pub permission_modes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelOption {
    pub id: String,
    pub provider: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffortOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Loading,
    Idle,
    Running,
    Approval,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Message {
    User {
        id: u64,
        text: String,
    },
    Assistant {
        id: u64,
        text: String,
        streaming: bool,
    },
    Thinking {
        id: u64,
        text: String,
        streaming: bool,
        duration_ms: Option<u64>,
    },
    Tool {
        id: u64,
        name: String,
        summary: String,
        status: ToolStatus,
        output: Option<String>,
    },
    Notice {
        id: u64,
        text: String,
        tone: NoticeTone,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    AwaitingPermission,
    Denied,
    Done,
    Failed,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeTone {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Missing,
    ReadOnly,
    Busy,
    InvalidPrompt,
    NoAgent,
    Stale,
    Unavailable,
}
