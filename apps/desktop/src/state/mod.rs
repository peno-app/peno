//! Client-side reactive view of daemon-owned session state.
//!
//! The desktop never spawns agents or persists sessions. It connects to
//! `peno-daemon`, mirrors authoritative snapshots into signals the UI binds to,
//! and sends commands for user actions. Drafts, dialogs, window/tab visibility
//! and image previews stay local to the UI.

mod automations;
mod bots;
mod client;
pub mod composer;
mod git;
mod helpers;
mod mobile;
pub mod skills;
mod types;
pub(crate) mod ui_prefs;
pub(crate) mod voice_prefs;
pub(crate) mod workspace_drop;

pub use crate::update::{InstallAccess, UpdateInfo, UpdatePhase};
pub use automations::{
    Automation, AutomationId, AutomationInput, AutomationRun, AutomationRunId, AutomationRunStatus,
    AutomationRunTrigger, SchedulePreset, classify_cron, local_timezone, next_occurrence_ms,
    normalize_timezone, previous_occurrence_ms, validate_cron,
};
pub use bots::{
    BOT_DOC_MAX_CHARS, Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget, default_bot_memory,
    default_bot_soul,
};
pub(crate) use client::install::{InstallError, InstallPhase, can_install};
pub(crate) use client::under_test_runner;
pub use client::{Store, clamp_sidebar_width};
pub use git::{
    BranchBlocker, BranchChoices, BranchEnvironment, BranchRow, BranchSwitchError, BranchTarget,
    GitCheckout, GitOperation, WorktreeStatus, branch_choices, is_valid_branch_name,
    load_branch_environment, switch_branch,
};
pub use helpers::{permission_summary, tool_input_summary};
pub use mobile::{
    DEVICE_NAME_MAX_CHARS, MOBILE_SETTINGS_FILE, MobileSettingsFile, ROUTE_NAME_MAX_CHARS,
    RelayLine, RelaySelection, RouteInputError, load_mobile_settings, mobile_settings_path,
    next_route_id, normalize_device_name_text, save_mobile_settings, validate_route_input,
};
pub use peno_daemon_api::state::{FallbackReason, FollowUpBehavior, SendMode, SendOutcome};
pub use types::*;

pub(crate) use helpers::tool_action_text;

pub type SessionId = u64;
pub type WorkspaceId = u64;

// Width describes the resizable directory, excluding the fixed navigation rail.
pub use peno_daemon_api::state::{DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};
