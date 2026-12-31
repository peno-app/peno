//! Reactive app state and session runtime.
//!
//! - Structure (workspaces, session lists, item lists) lives in signals the UI binds to;
//! - Each timeline item owns a `Signal<ItemData>`: streaming text updates only that
//!   signal and never touches other rows;
//! - Non-reactive data (process handles, reducers, pending approvals) lives in `Stored`
//!   and is only accessed on the engine thread.
//!
//! Shared data types live in `types`; `Store` construction and accessors live in
//! `store`; behavior is split across `settings`, `workspaces`, `sessions`, `titles`,
//! `chat` and `events`.

pub use crate::link_state::{
    ENDPOINT_FILE, HostIdentityState, IDENTITY_FILE, LINKS_FILE, LinkRecord, has_saved_link,
    identity_path, links_path, load_identity, load_links, save_identity, save_links,
};
pub use crate::private_file::set_private;

pub mod automations;
pub mod bots;
mod chat;
mod events;
mod helpers;
mod permission;
pub mod persist;
mod quotas;
mod sessions;
mod settings;
pub mod snapshot;
mod titles;
mod workspaces;

pub mod composer;
pub mod git;
pub(crate) mod mobile;
mod model_log;
pub mod skills;

mod store;
mod types;

pub use automations::{
    AUTOMATIONS_FILE, Automation, AutomationId, AutomationInput, AutomationRun, AutomationRunId,
    AutomationRunStatus, AutomationRunTrigger, DueDecision, SchedulePreset, classify_cron,
    local_timezone, next_occurrence_ms, normalize_timezone, previous_occurrence_ms, validate_cron,
};
pub use bots::{
    BOT_DOC_MAX_CHARS, Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget, default_bot_memory,
    default_bot_soul, strip_bot_preamble,
};
pub use composer::{Attachment, ComposerDraft};
pub use git::{
    BranchBlocker, BranchChoices, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget,
    GitCheckout, GitOperation, WorktreeStatus, branch_choices, is_valid_branch_name,
    load_branch_environment, switch_branch,
};
pub use helpers::{permission_summary, tool_input_summary};
pub use store::*;
pub use types::*;

pub(crate) use helpers::tool_action_text;
use helpers::truncate_chars;
pub(crate) use workspaces::fetch_github_avatar;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::compat::prelude::*;

use crate::agent::detect;
use crate::agent::events::{
    AgentEvent, EffortOption, EffortState, InputAttachment, MessageAttachment, ModelInfo,
    PermissionMode, TurnFinished,
};
use crate::agent::provider::{
    self, ALL_PROVIDERS, DEFAULT_PROVIDER, LaunchConfig, LoadedHistory, Provider, ProviderKind,
};
use crate::agent::reducer::{Change, Item, NoticeTone, Reducer, ToolStatus};
use crate::agent::runtime::{RuntimeEvent, spawn_process};
use crate::agent::title::{TITLE_MAX_CHARS, seed_title};
use crate::i18n::{LanguagePreference, tr};

pub type SessionId = u64;
pub type WorkspaceId = u64;

pub const DEFAULT_SIDEBAR_WIDTH: f32 = 244.0;
pub const MIN_SIDEBAR_WIDTH: f32 = 220.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 520.0;

pub fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
    } else {
        DEFAULT_SIDEBAR_WIDTH
    }
}
