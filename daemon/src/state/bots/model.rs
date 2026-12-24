//! Bot data: identity, launch defaults and the input form saves.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::agent::events::{ModelInfo, PermissionMode};
use crate::agent::provider::ProviderKind;

pub type BotId = u64;

/// Built-in default avatars, in display order.
pub const BOT_AVATAR_IDS: &[&str] = &["bunny", "bear", "frog"];

pub fn is_bot_avatar(id: &str) -> bool {
    BOT_AVATAR_IDS.contains(&id)
}

/// The default avatar assigned to a bot that has not picked one.
pub fn default_bot_avatar(id: BotId) -> &'static str {
    match id.saturating_sub(1) % BOT_AVATAR_IDS.len() as u64 {
        0 => "bunny",
        1 => "bear",
        _ => "frog",
    }
}

/// A long-lived local agent identity with its own persona, memory files and chats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: BotId,
    pub name: String,
    /// One-line purpose shown in settings; seeded into SOUL.md when created.
    #[serde(default)]
    pub summary: String,
    /// Built-in avatar id (`bunny`, `bear` or `frog`); empty falls back by id.
    #[serde(default)]
    pub avatar: String,
    /// The open workspace folder new chats start in.
    pub workspace_path: String,
    /// Agent provider name (`claude`, `pi`, `codex`, ...).
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub permission_mode: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub created_at: u64,
    pub updated_at: u64,
}

fn default_enabled() -> bool {
    true
}

impl Bot {
    pub fn provider_kind(&self) -> Option<ProviderKind> {
        ProviderKind::from_name(&self.provider)
    }

    pub fn permission(&self) -> PermissionMode {
        PermissionMode::from_name(&self.permission_mode).unwrap_or(PermissionMode::Ask)
    }

    pub fn avatar_id(&self) -> &str {
        if is_bot_avatar(&self.avatar) {
            &self.avatar
        } else {
            default_bot_avatar(self.id)
        }
    }

    /// A bound workspace is usable only while its folder exists; standalone
    /// bots (empty `workspace_path`) are always usable.
    pub fn workspace_available(&self) -> bool {
        let bound = self.workspace_path.trim();
        bound.is_empty() || Path::new(bound).is_dir()
    }
}

/// What creating or editing a bot needs from settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotInput {
    pub name: String,
    pub summary: String,
    pub avatar: String,
    pub workspace_path: String,
    pub provider: String,
    pub model: Option<ModelInfo>,
    pub effort: Option<String>,
    pub permission_mode: String,
    pub enabled: bool,
    pub soul: String,
    pub memory: String,
}

/// Which bot the standalone settings window is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotSettingsTarget {
    New,
    Bot(BotId),
}

/// A bot chat session found in one of its workspace's session lists.
#[derive(Clone, Copy, PartialEq)]
pub struct BotSessionRef {
    pub workspace: crate::state::WorkspaceModel,
    pub workspace_index: usize,
    pub entry: crate::state::SessionEntry,
    pub home: bool,
}
