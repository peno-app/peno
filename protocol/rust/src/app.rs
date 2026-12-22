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
    New {},
    Send { session: u64, text: String },
    Stop { session: u64 },
    Respond {
        session: u64,
        request_id: String,
        decision: Decision,
    },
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
        sessions: Vec<Session>,
        truncated: bool,
        capabilities: Capabilities,
    },
    Conversation {
        session: Session,
        messages: Vec<Message>,
        interaction: Option<Interaction>,
        truncated: bool,
        capabilities: Capabilities,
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
pub struct Session {
    pub id: u64,
    pub title: String,
    pub agent: String,
    pub status: Status,
    pub writable: bool,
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
#[serde(deny_unknown_fields)]
pub struct Message {
    pub id: u64,
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
    Notice,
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
}
