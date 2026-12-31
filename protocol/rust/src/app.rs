//! Session v1 messages. Serialized only inside the authenticated Noise transport.
use serde::{Deserialize, Serialize};

mod directory;
pub use directory::DirectoryReceiver;

pub const MAX_PROMPT_BYTES: usize = 16 * 1024;
pub const MAX_FRAME_BYTES: usize = 60 * 1024;
pub const MAX_ATTACHMENTS: usize = 8;
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
pub const ATTACHMENT_CHUNK_BYTES: usize = 24 * 1024;
/// Largest latency sample the host records from a phone report.
pub const MAX_LATENCY_MS: u32 = 60_000;

fn is_zero(value: &usize) -> bool {
    *value == 0
}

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
    Workspaces {},
    SelectWorkspace {
        workspace: u64,
    },
    RenameWorkspace {
        workspace: u64,
        #[serde(default)]
        name: Option<String>,
    },
    SetWorkspaceIcon {
        workspace: u64,
        #[serde(default)]
        icon: Option<String>,
    },
    SetWorkspaceIconImage {
        workspace: u64,
        attachment: AttachmentMeta,
    },
    RefreshWorkspaceIcon {
        workspace: u64,
    },
    LoadWorkspaceIcon {
        workspace: u64,
        hash: String,
    },
    RemoveWorkspace {
        workspace: u64,
    },
    Open {
        session: u64,
    },
    New {
        #[serde(default)]
        agent: Option<String>,
        /// Existing non-bot workspace on the host; omitted creates in the link's selected workspace.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<u64>,
    },
    Send {
        session: u64,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picked_skill: Option<String>,
    },
    SendAttachments {
        session: u64,
        #[serde(default)]
        text: String,
        attachments: Vec<AttachmentMeta>,
    },
    Stop {
        session: u64,
    },
    WithdrawQueued {
        session: u64,
        id: u64,
    },
    RemoveQueued {
        session: u64,
        id: u64,
    },
    PromoteQueued {
        session: u64,
        id: u64,
    },
    ResumeQueue {
        session: u64,
    },
    Respond {
        session: u64,
        request_id: String,
        decision: Decision,
    },
    History {
        session: u64,
        before: u64,
    },
    Skills {
        session: u64,
        offset: usize,
    },
    Rename {
        session: u64,
        title: String,
    },
    Delete {
        session: u64,
    },
    Pin {
        session: u64,
        pinned: bool,
    },
    Archive {
        session: u64,
        archived: bool,
    },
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
    /// Re-check the open session's model catalog; `force` bypasses TTL/backoff.
    RefreshModels {
        session: u64,
        #[serde(default)]
        force: bool,
    },
    SetPermissionMode {
        session: u64,
        mode: String,
    },
    /// Subscribe to the host's provider quota cards while the phone shows Usage.
    Quotas {},
    /// Queue an immediate usage refresh for all providers or one provider id.
    RefreshQuotas {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QueuedPrompt {
    pub id: u64,
    pub text: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub attachment_count: usize,
}

impl<'de> Deserialize<'de> for QueuedPrompt {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Text(String),
            Item(RawQueuedPrompt),
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawQueuedPrompt {
            id: u64,
            text: String,
            #[serde(default)]
            attachment_count: usize,
        }

        match Wire::deserialize(deserializer)? {
            Wire::Text(text) => Ok(Self {
                id: 0,
                text,
                attachment_count: 0,
            }),
            Wire::Item(item) => Ok(Self {
                id: item.id,
                text: item.text,
                attachment_count: item.attachment_count,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentMeta {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub sha256: String,
}

impl AttachmentMeta {
    pub fn valid(&self) -> bool {
        self.id != 0
            && (1..=MAX_ATTACHMENT_BYTES as u64).contains(&self.size)
            && !self.name.trim().is_empty()
            && self.name.len() <= 255
            && !matches!(self.name.as_str(), "." | "..")
            && !self.name.contains(['/', '\\', ':'])
            && !self.name.chars().any(char::is_control)
            && self.mime.len() <= 127
            && self.mime.contains('/')
            && self
                .mime
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-/".contains(&b))
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PhoneFrame {
    #[serde(rename = "device_info")]
    DeviceInfo {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        os: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        os_version: Option<String>,
    },
    /// Phone-set display name; null or blank restores the system default name.
    #[serde(rename = "set_device_name")]
    SetDeviceName {
        #[serde(default)]
        name: Option<String>,
    },
    #[serde(rename = "unpair")]
    Unpair {},
    #[serde(rename = "attachment_start")]
    AttachmentStart { meta: AttachmentMeta, total: u32 },
    #[serde(rename = "attachment_chunk")]
    AttachmentChunk {
        id: u64,
        index: u32,
        total: u32,
        data: String,
    },
    /// Latency probe sent out of band while the link is online.
    Ping { id: u64 },
    /// Phone-measured application RTT, mirrored to the desktop device list.
    LatencyReport { rtt_ms: u32 },
    /// Sent once after direct pairing when the invitation also carried a relay: whether the
    /// phone completed the secondary relay enrollment and kept relay credentials.
    PairingStatus { relay_bound: bool },
}

/// Host-to-phone frames that are not view updates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostEvent {
    /// Echo of a phone latency probe.
    Pong { id: u64 },
    /// Host display name, sent when the session becomes ready and whenever it changes.
    HostName { name: String },
}

/// Any application frame sent from the host to the phone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HostOut {
    Event(HostEvent),
    Update(Box<Update>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HostFrame {
    Query(Query),
    Phone(PhoneFrame),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    /// Zero for an unsolicited change to the current view.
    pub reply: u64,
    pub view: View,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum View {
    Workspaces {
        active: u64,
        workspaces: Vec<Workspace>,
        agent: Option<String>,
        agents: Vec<AgentOption>,
        capabilities: Capabilities,
        /// The next frame continues this same directory snapshot.
        more: bool,
    },
    Sessions {
        workspace: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        workspace_count: usize,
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
        queued: Vec<QueuedPrompt>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        queue_paused: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        can_steer: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        steering_id: Option<u64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        steer_interrupts: bool,
        controls: Box<SessionControls>,
        has_more: bool,
        truncated: bool,
        capabilities: Capabilities,
    },
    QueuedDraft {
        session: u64,
        id: u64,
        text: String,
    },
    History {
        session: u64,
        messages: Vec<Message>,
        has_more: bool,
        truncated: bool,
    },
    Skills {
        session: u64,
        options: Vec<SlashOption>,
        has_more: bool,
    },
    Usage {
        quotas: Vec<ProviderQuota>,
        capabilities: Capabilities,
    },
    WorkspaceIcon {
        workspace: u64,
        hash: String,
        mime: String,
        data: String,
    },
    Error {
        reason: Problem,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaStatus {
    #[default]
    Loading,
    Ready,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaWindow {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuotaError {
    NotSignedIn,
    Unauthorized,
    NoSubscription,
    UnsupportedPlan {
        plan_id: String,
    },
    RateLimited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_after_ms: Option<u64>,
    },
    Http {
        status: u16,
    },
    Timeout,
    Network,
    InvalidResponse,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderQuota {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default)]
    pub status: QuotaStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<QuotaWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<QuotaError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

/// One slash candidate projected to the phone. It contains no skill path or file contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlashOption {
    pub token: String,
    pub description: String,
    pub group: SlashGroup,
    pub local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlashGroup {
    Local,
    Agent,
    Skill,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queue_actions: bool,
    pub controls: bool,
    pub manage: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attachments: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skills: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quotas: bool,
    /// Host answers out-of-band `ping` frames with `pong`, so the phone may sample RTT.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub latency: bool,
    /// Host accepts `set_device_name` and exposes the phone's custom display name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub device_name: bool,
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
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkspaceIcon {
    Builtin { id: String },
    Image { hash: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    /// Built-in icon or content-addressed image icon, absent for the default folder icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<WorkspaceIcon>,
    /// Ordered session summaries. A large workspace may span consecutive frames.
    pub sessions: Vec<Session>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: u64,
    pub title: String,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub status: Status,
    pub writable: bool,
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    /// Single-line user or assistant message preview, only in session lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
    /// Untouched draft session: no user message yet, so the phone may still switch
    /// its workspace and agent before the first send.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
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
    /// Credit usage multiplier reported by subscription providers (e.g. `0.30x`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit_multiplier: Option<String>,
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
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        thumbnails: Vec<String>,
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
