//! Desktop daemon client and reactive mirror of daemon-owned state.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};
use peno_daemon_api::local::DesktopMessage;
use peno_daemon_api::local::ServerMessage;
use peno_daemon_api::quota::ProviderQuota;
use peno_daemon_api::state::snapshot::{
    ItemSnapshot as DaemonItemSnapshot, SessionSnapshot as DaemonSessionSnapshot,
    StateSnapshot as DaemonStateSnapshot, TimelineItemData as DaemonTimelineItemData,
    WorkspaceSnapshot as DaemonWorkspaceSnapshot,
};
use peno_daemon_api::state::{FollowUpBehavior, SendMode, SendOutcome};
use serde_json::{Value, json};

use crate::agent::events::{EffortOption, ModelInfo, PermissionMode};
use crate::agent::provider::{self, DEFAULT_PROVIDER, LaunchConfig, ProviderKind};
use crate::agent::reducer::ToolStatus;
use crate::agent::title::{TITLE_MAX_CHARS, seed_title};
use crate::i18n::{LanguagePreference, apply_language, tr};
use crate::update::{InstallAccess, UpdateInfo, UpdatePhase, UpdateProgress, UpdateTarget};

use super::automations::{Automation, AutomationInput, AutomationRun};
use super::bots::{Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget};
use super::composer::{self, ComposerDraft};
use super::git::GitCheckout;
use super::types::*;
use super::workspace_drop::FolderDropPreview;
use super::{DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, SessionId, WorkspaceId};

pub(crate) mod install;

mod convert;
mod store;
pub(crate) use store::under_test_runner;
#[cfg(test)]
mod tests;
mod transport;

use convert::*;
use transport::*;

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        text.chars().take(max).collect()
    }
}

fn draft_preview_title(draft: &ComposerDraft) -> String {
    let text = draft.text.trim();
    let title = if !text.is_empty() {
        seed_title(text, TITLE_MAX_CHARS).or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| truncate_chars(line, TITLE_MAX_CHARS))
        })
    } else {
        draft.attachments.first().and_then(|attachment| {
            seed_title(&attachment.name, TITLE_MAX_CHARS)
                .or_else(|| Some(truncate_chars(&attachment.name, TITLE_MAX_CHARS)))
        })
    };
    title.unwrap_or_else(|| tr("New Session", "新建会话").to_owned())
}

pub(crate) struct StoreInner {
    pub workspaces: Signal<Vec<WorkspaceModel>>,
    pub active_workspace: Signal<Option<usize>>,
    pub file_index: RefCell<HashMap<PathBuf, Vec<String>>>,
    pub skill_cache: RefCell<super::skills::SkillCache>,
    pub skill_revision: Signal<u64>,
    pub draft_sync_gates: RefCell<HashMap<SessionId, DraftSyncGate>>,
    pub agents: Signal<Vec<AgentStatus>>,
    installs: HashMap<ProviderKind, install::InstallJob>,
    pub settings_open: Signal<bool>,
    pub settings_tab: Signal<SettingsTab>,
    rename_target: Signal<Option<RenameTarget>>,
    pub sidebar_search_focus_request: Signal<bool>,
    pub workspace_settings: Signal<Option<WorkspaceId>>,
    pub automations: Signal<Vec<Automation>>,
    pub automation_runs: Signal<Vec<AutomationRun>>,
    main_pane: Signal<MainPane>,
    pub quotas: Signal<Vec<ProviderQuota>>,
    pub quota_refreshing: Signal<bool>,
    pub quota_enabled_providers: Signal<Vec<ProviderKind>>,
    pub bots: Signal<Vec<Bot>>,
    bots_open: Signal<bool>,
    last_bot: Cell<Option<BotId>>,
    last_project: Cell<Option<WorkspaceId>>,
    pub bot_settings: Signal<Option<BotSettingsTarget>>,
    pub image_preview: Signal<Option<ImagePreview>>,
    pub default_agent: Signal<Option<ProviderKind>>,
    pub default_models: Signal<HashMap<ProviderKind, ModelInfo>>,
    pub default_permission_modes: Signal<HashMap<ProviderKind, PermissionMode>>,
    pub remember_last_used: Signal<bool>,
    pub agent_launch: Signal<HashMap<ProviderKind, LaunchConfig>>,
    pub agent_models: Signal<HashMap<ProviderKind, AgentModelCatalog>>,
    pub theme: Signal<ThemePreference>,
    pub language: Signal<LanguagePreference>,
    pub voice_control: Stored<Option<crate::ui::composer::voice::VoiceControl>>,
    pub voice_language: Signal<peno_chat_presentation::speech::SpeechLanguage>,
    pub auto_title_summary: Signal<bool>,
    pub follow_up_behavior: Signal<FollowUpBehavior>,
    pub prevent_sleep: Signal<bool>,
    pub lan_access: Signal<bool>,
    pub http_proxy: Signal<String>,
    pub http_proxy_bypass: Signal<String>,
    pub sidebar_width: Signal<f32>,
    pub clock: Signal<Instant>,
    pub revision: Signal<u64>,
    pub daemon_dir: PathBuf,
    pub update_phase: Signal<UpdatePhase>,
    pub update_info: Signal<Option<UpdateInfo>>,
    pub update_target: Option<UpdateTarget>,
    pub update_access: Signal<InstallAccess>,
    pub current_version: Option<String>,
    pub folder_drop_preview: Signal<Option<FolderDropPreview>>,
    pub folder_drop_leave_gen: std::cell::Cell<u64>,
    pub workspace_drop_notice: Signal<Option<String>>,
    pub workspace_drop_notice_gen: std::cell::Cell<u64>,
    pub workspace_open_queue: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub composer_focus_request: Signal<Option<(u64, u32)>>,
    pub daemon_error: Signal<Option<String>>,
    pub ipc_worker: IpcWorker,
    pub in_flight_sends: RefCell<std::collections::HashSet<SessionId>>,
    /// Monotonic guards preventing an older RPC `CallResult` snapshot from
    /// overwriting a newer snapshot already applied from the subscription.
    pub rpc_seq_next: std::cell::Cell<u64>,
    pub rpc_seq_applied: std::cell::Cell<u64>,
    pub subscription_applies: std::cell::Cell<u64>,
}

/// Tracks submission order for guarded RPC snapshot application.
#[derive(Clone, Copy)]
pub(crate) struct RpcSnapshotGuard {
    seq: u64,
    subscription_applies: u64,
    skip_if_subscription_advanced: bool,
}

#[derive(Clone, Copy)]
pub struct Store {
    pub(super) inner: Stored<StoreInner>,
    pub(super) owner: Owner,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

pub fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
    } else {
        DEFAULT_SIDEBAR_WIDTH
    }
}

fn reconcile_items(
    owner: Owner,
    model: SessionModel,
    items: Vec<DaemonItemSnapshot>,
    base: Instant,
) {
    let existing = model.items.with_untracked(|slots| slots.clone());
    let mut by_key: HashMap<u64, ItemSlot> = existing
        .iter()
        .copied()
        .map(|slot| (slot.key, slot))
        .collect();
    let mut slots = Vec::with_capacity(items.len());
    for item in items {
        let DaemonItemSnapshot {
            key,
            id,
            data,
            started_ago_ms,
            finished_ago_ms,
            created_at_ms,
        } = item;
        let data = convert_item_data(data, base);
        let slot = if let Some(slot) = by_key.remove(&key)
            && slot.id == id
        {
            let reveal_image = matches!(
                &data,
                ItemData::Tool(tool)
                    if !tool.images.is_empty() && tool.status != ToolStatus::Failed
            ) && !slot.data.with_untracked(
                |item| matches!(item, ItemData::Tool(tool) if !tool.images.is_empty()),
            );
            set_if_changed(slot.data, data);
            if reveal_image {
                slot.open.set(true);
            }
            if let Some(ms) = finished_ago_ms {
                let finished = base - Duration::from_millis(ms);
                if slot.finished_at.with_untracked(|current| current.is_none()) {
                    slot.finished_at.set(Some(finished));
                }
            }
            slot
        } else {
            let started_at = started_ago_ms.map(|ms| base - Duration::from_millis(ms));
            let finished_at = finished_ago_ms.map(|ms| base - Duration::from_millis(ms));
            let open = matches!(
                &data,
                ItemData::Tool(tool)
                    if !tool.images.is_empty() && tool.status != ToolStatus::Failed
            );
            owner.run(|| ItemSlot {
                key,
                id,
                data: signal(data),
                open: signal(open),
                fold: signal(None),
                started_at,
                finished_at: signal(finished_at),
                created_at_ms,
            })
        };
        slots.push(slot);
    }
    set_if_changed(model.items, slots);
}
