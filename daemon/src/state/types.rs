//! Shared state data types: sessions, items, workspaces and preferences.

use std::collections::HashMap;
use std::time::Instant;

use crate::compat::prelude::*;

use crate::agent::events::{EffortState, ModelInfo, PermissionMode, SlashCommand};
use crate::agent::provider::ProviderKind;
use crate::agent::reducer::{Item, ItemId, NoticeTone, ToolItem, TurnSummary};
use crate::i18n::tr;

use super::composer::{Attachment, ComposerDraft};
use super::git::GitCheckout;
use super::{SessionId, WorkspaceId};

pub use peno_daemon_api::state::types::*;

/// A user message waiting for the active turn to finish.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedPrompt {
    pub id: u64,
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl QueuedPrompt {
    /// Plain-text summary for clients that render queued prompts as strings.
    pub fn display_text(&self) -> String {
        let text = self.text.trim();
        if !text.is_empty() {
            return text.to_owned();
        }
        let names: Vec<&str> = self
            .attachments
            .iter()
            .map(|attachment| attachment.name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        if names.is_empty() {
            tr("Attachment", "附件").to_owned()
        } else {
            names.join(", ")
        }
    }
}

/// Live timing of the turn being streamed.
#[derive(Debug, Default)]
pub(crate) struct TurnMetrics {
    pub(super) last_delta_at: Option<Instant>,
    pub(super) active_ms: f64,
    pub(super) streamed_chars: u64,
}

/// Metrics computed when a turn finishes.
pub(super) struct FinishedTurnMetrics {
    pub(super) output_tokens: u64,
    pub(super) generation_ms: u64,
    pub(super) speed_tps: Option<f64>,
}

/// Item data used for rendering (one signal per item).
#[derive(Debug, Clone, PartialEq)]
pub enum ItemData {
    User {
        text: String,
        attachments: Vec<crate::agent::events::MessageAttachment>,
    },
    Assistant {
        text: String,
        streaming: bool,
    },
    Thinking {
        text: String,
        streaming: bool,
        /// Start time of a live streaming block, used to measure its duration.
        started_at: Option<Instant>,
        /// Elapsed time once the block finished (None for replayed history).
        duration_ms: Option<u64>,
    },
    Tool(ToolItem),
    Notice {
        text: String,
        tone: NoticeTone,
    },
    TurnResult(TurnSummary),
    ModelSwitch {
        from: String,
        to: String,
    },
}

/// Compact preview text for list rows, shared by persistence and mobile views.
pub fn item_preview(data: &ItemData) -> Option<String> {
    let text = match data {
        ItemData::User { text, attachments } if text.trim().is_empty() => {
            attachments.first()?.name.rsplit(['/', '\\']).next()?
        }
        ItemData::User { text, .. } | ItemData::Assistant { text, .. } => text,
        _ => return None,
    };
    peno_chat_presentation::message_preview(text)
}

impl ItemData {
    pub(super) fn from_item(item: Item) -> Self {
        match item {
            Item::User {
                text, attachments, ..
            } => ItemData::User { text, attachments },
            Item::Assistant {
                text, streaming, ..
            } => ItemData::Assistant { text, streaming },
            Item::Thinking {
                text, streaming, ..
            } => ItemData::Thinking {
                text,
                streaming,
                started_at: streaming.then(Instant::now),
                duration_ms: None,
            },
            Item::Tool { tool, .. } => ItemData::Tool(tool),
            Item::Notice { text, tone, .. } => ItemData::Notice { text, tone },
            Item::TurnResult { summary, .. } => ItemData::TurnResult(summary),
            Item::ModelSwitch { from, to, .. } => ItemData::ModelSwitch { from, to },
        }
    }
}

/// An image shown large in the full-window viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePreview {
    pub src: String,
    pub alt: String,
}

/// One timeline entry: stable key, data signal and expanded state.
#[derive(Clone, Copy)]
pub struct ItemSlot {
    /// Stable key for this slot across the Store lifetime; group folds key on it.
    pub key: u64,
    /// Reducer-local item id (stable within this session's timeline).
    pub id: ItemId,
    pub data: Signal<ItemData>,
    /// Expanded state for a thinking block or tool card's own details.
    pub open: Signal<bool>,
    /// Reader's explicit open/closed choice for the process group this slot heads.
    /// `None` follows the group's live state (open while active, collapsed when settled).
    pub fold: Signal<Option<bool>>,
    /// When this step first appeared live; `None` for history replayed from disk.
    pub started_at: Option<Instant>,
    /// When this step finished streaming/running; `None` while active or in history.
    pub finished_at: Signal<Option<Instant>>,
    /// Wall-clock creation time (Unix milliseconds), when known.
    pub created_at_ms: Option<u64>,
}

impl ItemSlot {
    pub(crate) fn dispose(self) {
        self.data.dispose();
        self.open.dispose();
        self.fold.dispose();
        self.finished_at.dispose();
    }
}

impl PartialEq for ItemSlot {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
    }
}

#[derive(Clone, Copy)]
pub struct SessionModel {
    pub id: SessionId,
    pub meta: Signal<SessionMeta>,
    /// Timeline items (each with its own `Signal<ItemData>`).
    pub items: Signal<Vec<ItemSlot>>,
    pub permission: Signal<Option<PendingPermission>>,
    /// Needs the user's attention (waiting for approval / turn finished while user is elsewhere).
    pub attention: Signal<bool>,
    /// Model catalog of the session's provider (empty until loaded).
    pub models: Signal<Vec<ModelInfo>>,
    /// Whether the provider answered the model catalog request.
    pub models_loaded: Signal<bool>,
    /// Permission modes available for this session (narrowed to what the
    /// agent advertises after the ACP handshake).
    pub permission_modes: Signal<Vec<PermissionMode>>,
    /// Per-session composer draft (text, caret and attachments).
    pub draft: Signal<ComposerDraft>,
    /// Slash commands advertised by the provider.
    pub slash_commands: Signal<Vec<SlashCommand>>,
    /// Token speed and usage statistics for this session.
    pub stats: Signal<SessionStats>,
    /// Reasoning/thinking effort choices and the active selection.
    pub effort: Signal<EffortState>,
    /// Last effective reasoning effort per model in this session, keyed by
    /// [`effort_map_key`]. Absent: no choice recorded yet; `Some(None)`: the
    /// model's default effort.
    pub effort_by_model: Signal<HashMap<String, Option<String>>>,
    /// Whether a manual title regeneration is in flight.
    pub title_pending: Signal<bool>,
    /// Whether the timeline currently shows live work (streaming text,
    /// streaming thinking, or a running tool) for the current turn.
    pub active_output: Signal<bool>,
    /// Prompts queued until the active turn finishes (shared by desktop and phone).
    pub queue: Signal<Vec<QueuedPrompt>>,
    /// The user stopped the active turn while prompts were queued.
    pub queue_paused: Signal<bool>,
}

impl SessionModel {
    pub(crate) fn dispose(self) {
        let slots = self.items.with_untracked(|slots| slots.clone());
        for slot in slots {
            slot.dispose();
        }
        self.meta.dispose();
        self.items.dispose();
        self.permission.dispose();
        self.attention.dispose();
        self.models.dispose();
        self.models_loaded.dispose();
        self.permission_modes.dispose();
        self.draft.dispose();
        self.slash_commands.dispose();
        self.stats.dispose();
        self.effort.dispose();
        self.effort_by_model.dispose();
        self.title_pending.dispose();
        self.active_output.dispose();
        self.queue.dispose();
        self.queue_paused.dispose();
    }
}

impl PartialEq for SessionModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Clone, Copy)]
pub struct SessionEntry {
    pub id: SessionId,
    pub model: SessionModel,
}

/// A saved session being restored into a workspace.
#[derive(Debug, Clone)]
pub(crate) struct RestoredSession {
    pub model_log: super::model_log::ModelLog,
    pub(super) kind: ProviderKind,
    pub(super) id: String,
    pub(super) title: Option<String>,
    pub(super) title_source: TitleSource,
    pub(super) title_stage: TitleStage,
    pub(super) updated_at: u64,
    pub(super) model: Option<ModelInfo>,
    pub(super) effort: Option<String>,
    pub(super) efforts_by_model: HashMap<String, Option<String>>,
    pub(super) permission_mode: Option<String>,
    pub(super) context_tokens: Option<u64>,
    pub(super) context_window: Option<u64>,
    pub(super) pinned: bool,
    pub(super) archived: bool,
    pub(super) automation_id: Option<u64>,
    pub(super) bot_id: Option<u64>,
    pub(super) bot_home: bool,
    pub(super) preview: Option<String>,
}

impl PartialEq for WorkspaceModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl PartialEq for SessionEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Clone, Copy)]
pub struct WorkspaceModel {
    pub id: WorkspaceId,
    pub path: Signal<SharedString>,
    /// Bot that owns this hidden home workspace, when it belongs to a bot.
    pub bot_owner: Option<u64>,
    pub sessions: Signal<Vec<SessionEntry>>,
    pub active: Signal<Option<SessionId>>,
    /// Current Git branch or detached commit (None outside a repo).
    pub git: Signal<Option<GitCheckout>>,
    /// Workspace icon (built-in, uploaded image, or discovered repository avatar).
    pub icon: Signal<WorkspaceIcon>,
    /// Content-addressed 64x64 PNG thumbnail for image icons.
    pub icon_thumb: Signal<Option<WorkspaceThumb>>,
    /// Custom display name; `None` shows the folder name.
    pub name: Signal<Option<SharedString>>,
    /// Whether the workspace's session list is collapsed.
    pub collapsed: Signal<bool>,
    /// Last selection made in this workspace, reused by its new sessions.
    pub last_selection: Signal<Option<SessionSelection>>,
}

impl WorkspaceModel {
    pub(crate) fn dispose(self) {
        self.path.dispose();
        self.sessions.dispose();
        self.active.dispose();
        self.git.dispose();
        self.icon.dispose();
        self.icon_thumb.dispose();
        self.name.dispose();
        self.collapsed.dispose();
        self.last_selection.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_icon_persisted_values_round_trip() {
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("builtin:rocket")),
            WorkspaceIcon::BuiltIn("rocket".into())
        );
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("builtin:unknown")),
            WorkspaceIcon::None
        );
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("file:/definitely/missing/icon.png")),
            WorkspaceIcon::None
        );
        assert_eq!(
            WorkspaceIcon::BuiltIn("star".into())
                .to_persisted()
                .as_deref(),
            Some("builtin:star")
        );
        assert_eq!(WorkspaceIcon::None.to_persisted(), None);
    }

    #[test]
    fn session_stats_average_speed_and_total_tokens() {
        let stats = SessionStats {
            turns: 2,
            input_tokens: 1_000,
            output_tokens: 300,
            cache_read_tokens: 200,
            cache_creation_tokens: 50,
            generation_ms: 3_000,
            last_output_tokens: Some(150),
            last_generation_ms: Some(1_500),
            last_speed_tps: Some(100.0),
            peak_speed_tps: Some(120.0),
            ..Default::default()
        };
        assert_eq!(stats.total_tokens(), 1_550);
        assert!((stats.average_speed_tps().unwrap() - 100.0).abs() < 1e-9);
        assert_eq!(SessionStats::default().average_speed_tps(), None);
    }
}
