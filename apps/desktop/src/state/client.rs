//! Desktop daemon client and reactive mirror of daemon-owned state.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};
use peno_daemon::local::{DesktopMessage, ServerMessage};
use peno_daemon::quota::ProviderQuota;
use peno_daemon::state::snapshot::{
    ItemSnapshot as DaemonItemSnapshot, SessionSnapshot as DaemonSessionSnapshot,
    StateSnapshot as DaemonStateSnapshot, TimelineItemData as DaemonTimelineItemData,
    WorkspaceSnapshot as DaemonWorkspaceSnapshot,
};
use peno_daemon::state::{FollowUpBehavior, SendMode, SendOutcome};
use serde_json::{Value, json};

use crate::agent::events::{EffortOption, ModelInfo, PermissionMode};
use crate::agent::provider::{self, DEFAULT_PROVIDER, LaunchConfig, ProviderKind};
use crate::agent::reducer::ToolStatus;
use crate::agent::title::{TITLE_MAX_CHARS, seed_title};
use crate::i18n::{LanguagePreference, apply_language, tr};
use crate::update::{UpdateInfo, UpdatePhase, UpdateProgress, UpdateTarget};

use super::automations::{Automation, AutomationInput, AutomationRun};
use super::bots::{Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget};
use super::composer::{self, ComposerDraft};
use super::git::GitCheckout;
use super::types::*;
use super::workspace_drop::FolderDropPreview;
use super::{DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, SessionId, WorkspaceId};

static IN_PROCESS_DAEMONS: LazyLock<Mutex<Vec<peno_daemon::local::Background>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn set_if_changed<T: PartialEq + 'static>(signal: Signal<T>, value: T) {
    if signal.with_untracked(|current| current != &value) {
        signal.set(value);
    }
}

fn connect_daemon(dir: &Path) -> Result<(TcpStream, String), String> {
    match peno_daemon::local::connect_or_spawn_blocking(dir) {
        Ok(found) => Ok(found),
        Err(error) if error.contains("binary not found") => {
            let background = peno_daemon::local::spawn_background(dir.to_path_buf())?;
            IN_PROCESS_DAEMONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(background);
            peno_daemon::local::connect_or_spawn_blocking(dir)
        }
        Err(error) => Err(error),
    }
}

fn write_frame(stream: &mut TcpStream, message: &impl serde::Serialize) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    stream.flush()
}

fn read_frame(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<ServerMessage>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    serde_json::from_str::<ServerMessage>(&line)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

enum VerifiedDaemon {
    Ready(BufReader<TcpStream>),
    BuildMismatch { actual: Option<String> },
}

fn open_verified_daemon_blocking(dir: &Path, timeout: Duration) -> Result<VerifiedDaemon, String> {
    let (mut stream, token) = connect_daemon(dir)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|error| error.to_string())?;
    write_frame(&mut stream, &DesktopMessage::Hello { token })
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    loop {
        match read_frame(&mut reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::Welcome { build, .. }) => {
                if build.as_deref() == Some(peno_daemon::local::BUILD_ID) {
                    return Ok(VerifiedDaemon::Ready(reader));
                }
                return Ok(VerifiedDaemon::BuildMismatch { actual: build });
            }
            Some(_) => continue,
            None => return Err("daemon closed before welcome".to_owned()),
        }
    }
}

fn daemon_outdated_error() -> String {
    tr(
        "The background service is out of date. Restart Peno to finish updating.",
        "后台服务版本过旧，请重启 Peno 以完成更新。",
    )
    .to_owned()
}

fn connect_verified_daemon_blocking(
    dir: &Path,
    timeout: Duration,
    allow_debug_restart: bool,
) -> Result<BufReader<TcpStream>, String> {
    match open_verified_daemon_blocking(dir, timeout)? {
        VerifiedDaemon::Ready(reader) => Ok(reader),
        VerifiedDaemon::BuildMismatch { actual } => {
            eprintln!(
                "peno desktop: daemon build mismatch (expected {}, found {})",
                peno_daemon::local::BUILD_ID,
                actual.as_deref().unwrap_or("legacy"),
            );
            if cfg!(debug_assertions) && allow_debug_restart {
                eprintln!("peno desktop: restarting background daemon");
                peno_daemon::local::shutdown_blocking(dir);
                match open_verified_daemon_blocking(dir, timeout)? {
                    VerifiedDaemon::Ready(reader) => {
                        eprintln!("peno desktop: replaced outdated background daemon");
                        Ok(reader)
                    }
                    VerifiedDaemon::BuildMismatch { actual } => {
                        eprintln!(
                            "peno desktop: daemon build still mismatched after restart (found {})",
                            actual.as_deref().unwrap_or("legacy"),
                        );
                        Err(tr(
                            "The background service could not be updated automatically. Quit any running peno-daemon, run `cargo build --manifest-path daemon/Cargo.toml`, then restart Peno.",
                            "无法自动替换旧的后台服务。请先退出已有的 peno-daemon，运行 `cargo build --manifest-path daemon/Cargo.toml`，然后重启 Peno。",
                        )
                        .to_owned())
                    }
                }
            } else {
                Err(daemon_outdated_error())
            }
        }
    }
}

fn call_method_io(
    dir: &Path,
    method: &str,
    args: Value,
) -> Result<(Result<Value, String>, DaemonStateSnapshot), String> {
    let mut reader = connect_verified_daemon_blocking(dir, Duration::from_secs(30), false)?;
    let vars: HashMap<String, String> = std::env::vars().collect();
    write_frame(reader.get_mut(), &DesktopMessage::Environment { vars })
        .map_err(|error| error.to_string())?;
    write_frame(
        reader.get_mut(),
        &DesktopMessage::Call {
            id: 1,
            method: method.to_owned(),
            args,
        },
    )
    .map_err(|error| error.to_string())?;
    loop {
        match read_frame(&mut reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::CallResult {
                id: 1,
                result,
                snapshot,
            }) => {
                return Ok((result, snapshot));
            }
            Some(_) => continue,
            None => return Err("daemon closed before reply".to_owned()),
        }
    }
}

async fn call_method_async(
    daemon_dir: PathBuf,
    method: String,
    args: Value,
) -> Result<(Result<Value, String>, DaemonStateSnapshot), String> {
    tokio::task::spawn_blocking(move || call_method_io(&daemon_dir, &method, args))
        .await
        .map_err(|error| format!("daemon IPC task failed: {error}"))?
}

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

fn convert_status(status: peno_daemon::state::SessionStatus) -> SessionStatus {
    match status {
        peno_daemon::state::SessionStatus::Idle => SessionStatus::Idle,
        peno_daemon::state::SessionStatus::Running => SessionStatus::Running,
        peno_daemon::state::SessionStatus::WaitingPermission => SessionStatus::WaitingPermission,
    }
}

fn convert_title_source(source: peno_daemon::state::TitleSource) -> TitleSource {
    match source {
        peno_daemon::state::TitleSource::Default => TitleSource::Default,
        peno_daemon::state::TitleSource::Auto => TitleSource::Auto,
        peno_daemon::state::TitleSource::User => TitleSource::User,
    }
}

fn convert_title_stage(stage: peno_daemon::state::TitleStage) -> TitleStage {
    match stage {
        peno_daemon::state::TitleStage::Seed => TitleStage::Seed,
        peno_daemon::state::TitleStage::Refined => TitleStage::Refined,
    }
}

fn convert_meta(meta: peno_daemon::state::SessionMeta) -> SessionMeta {
    SessionMeta {
        title: meta.title,
        title_source: convert_title_source(meta.title_source),
        title_stage: convert_title_stage(meta.title_stage),
        status: convert_status(meta.status),
        provider: meta.provider,
        session_id: meta.session_id,
        started: meta.started,
        draft: meta.draft,
        model: meta.model,
        permission_mode: meta.permission_mode,
        cost_usd: meta.cost_usd,
        context_tokens: meta.context_tokens,
        context_window: meta.context_window,
        context_ratio: meta.context_ratio,
        updated_at: meta.updated_at,
        pinned: meta.pinned,
        archived: meta.archived,
        automation_id: meta.automation_id,
        bot_id: meta.bot_id,
        bot_home: meta.bot_home,
    }
}

fn convert_stats(stats: peno_daemon::state::SessionStats) -> SessionStats {
    SessionStats {
        turns: stats.turns,
        input_tokens: stats.input_tokens,
        output_tokens: stats.output_tokens,
        cache_read_tokens: stats.cache_read_tokens,
        cache_creation_tokens: stats.cache_creation_tokens,
        generation_ms: stats.generation_ms,
        last_output_tokens: stats.last_output_tokens,
        last_generation_ms: stats.last_generation_ms,
        last_speed_tps: stats.last_speed_tps,
        peak_speed_tps: stats.peak_speed_tps,
        live_output_tokens: stats.live_output_tokens,
        live_active_ms: stats.live_active_ms,
        live_speed_tps: stats.live_speed_tps,
    }
}

fn convert_agent_status(status: peno_daemon::state::AgentStatus) -> AgentStatus {
    AgentStatus {
        kind: status.kind,
        installed: status.installed,
        path: status.path,
        enabled: status.enabled,
        version: status.version,
    }
}

fn convert_catalog(catalog: peno_daemon::state::AgentModelCatalog) -> AgentModelCatalog {
    AgentModelCatalog {
        models: catalog.models,
        efforts: catalog.efforts,
        effort_config_id: catalog.effort_config_id,
        effort_selected: catalog.effort_selected,
        effort_allow_default: catalog.effort_allow_default,
        model_efforts: catalog.model_efforts,
        loaded: catalog.loaded,
        loading: catalog.loading,
        fetched_at: catalog.fetched_at,
        input_stamp: catalog.input_stamp,
        cli_version: catalog.cli_version,
        failed_at: catalog.failed_at,
    }
}

fn convert_checkout(checkout: peno_daemon::state::GitCheckout) -> GitCheckout {
    match checkout {
        peno_daemon::state::GitCheckout::Branch(name) => GitCheckout::Branch(name),
        peno_daemon::state::GitCheckout::Detached(short) => GitCheckout::Detached(short),
    }
}

fn convert_serde<T: serde::Serialize, U: for<'de> serde::Deserialize<'de>>(value: T) -> U {
    serde_json::from_value(serde_json::to_value(value).expect("serialize daemon snapshot value"))
        .expect("deserialize client snapshot value")
}

fn convert_item_data(data: DaemonTimelineItemData, base: Instant) -> ItemData {
    match data {
        DaemonTimelineItemData::User { text, attachments } => ItemData::User { text, attachments },
        DaemonTimelineItemData::Assistant { text, streaming } => {
            ItemData::Assistant { text, streaming }
        }
        DaemonTimelineItemData::Thinking {
            text,
            streaming,
            started_ago_ms,
            duration_ms,
        } => ItemData::Thinking {
            text,
            streaming,
            started_at: started_ago_ms.map(|ms| base - Duration::from_millis(ms)),
            duration_ms,
        },
        DaemonTimelineItemData::Tool(tool) => ItemData::Tool(tool),
        DaemonTimelineItemData::Notice { text, tone } => ItemData::Notice { text, tone },
        DaemonTimelineItemData::TurnResult(summary) => ItemData::TurnResult(summary),
    }
}

pub(crate) struct StoreInner {
    pub workspaces: Signal<Vec<WorkspaceModel>>,
    pub active_workspace: Signal<Option<usize>>,
    pub file_index: RefCell<HashMap<PathBuf, Vec<String>>>,
    pub skill_index: RefCell<HashMap<(PathBuf, ProviderKind), Vec<super::skills::AgentSkill>>>,
    pub agents: Signal<Vec<AgentStatus>>,
    pub settings_open: Signal<bool>,
    pub settings_tab: Signal<SettingsTab>,
    pub session_rename_request: Signal<Option<SessionId>>,
    pub sidebar_search_focus_request: Signal<bool>,
    pub workspace_settings: Signal<Option<WorkspaceId>>,
    pub automations: Signal<Vec<Automation>>,
    pub automation_runs: Signal<Vec<AutomationRun>>,
    pub automations_open: Signal<bool>,
    pub quotas: Signal<Vec<ProviderQuota>>,
    pub quota_enabled_providers: Signal<Vec<ProviderKind>>,
    pub usage_open: Signal<bool>,
    pub bots: Signal<Vec<Bot>>,
    pub bot_settings: Signal<Option<BotSettingsTarget>>,
    pub image_preview: Signal<Option<ImagePreview>>,
    pub default_agent: Signal<Option<ProviderKind>>,
    pub default_models: Signal<HashMap<ProviderKind, ModelInfo>>,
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
    pub update_can_install: bool,
    pub current_version: Option<String>,
    pub folder_drop_preview: Signal<Option<FolderDropPreview>>,
    pub folder_drop_leave_gen: std::cell::Cell<u64>,
    pub workspace_drop_notice: Signal<Option<String>>,
    pub workspace_drop_notice_gen: std::cell::Cell<u64>,
    pub folder_drop_open_queue: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub composer_focus_request: Signal<Option<(u64, u32)>>,
    pub daemon_error: Signal<Option<String>>,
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

impl Store {
    pub fn new() -> Self {
        let owner = Owner::current();
        let env_dir = std::env::var_os("NSH_PENO_DAEMON_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let app_dir = data_dir();
        let daemon_dir = env_dir
            .clone()
            .or_else(|| app_dir.clone())
            .unwrap_or_else(peno_daemon::local::state_dir);
        let clock = signal(Instant::now());
        let update_target = UpdateTarget::discover();
        let update_supported = update_target.is_some();
        let update_can_install = update_target
            .as_ref()
            .is_some_and(UpdateTarget::can_install);
        let current_version = update_target
            .as_ref()
            .map(|target| target.version().to_owned())
            .or_else(|| nsh_core::element::app_info().and_then(|info| info.version));
        super::voice_prefs::capture_system_locale_early();
        let store = Store {
            owner,
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                skill_index: RefCell::new(HashMap::new()),
                agents: signal(Vec::new()),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                session_rename_request: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                automations: signal(Vec::new()),
                automation_runs: signal(Vec::new()),
                automations_open: signal(false),
                quotas: signal(Vec::new()),
                quota_enabled_providers: signal(Vec::new()),
                usage_open: signal(false),
                bots: signal(Vec::new()),
                bot_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(None),
                default_models: signal(HashMap::new()),
                agent_launch: signal(HashMap::new()),
                agent_models: signal(HashMap::new()),
                theme: signal(ThemePreference::System),
                language: signal(LanguagePreference::Auto),
                voice_control: stored(None),
                voice_language: signal(super::voice_prefs::load()),
                auto_title_summary: signal(false),
                follow_up_behavior: signal(FollowUpBehavior::Queue),
                prevent_sleep: signal(false),
                lan_access: signal(false),
                http_proxy: signal(String::new()),
                http_proxy_bypass: signal(String::new()),
                sidebar_width: signal(DEFAULT_SIDEBAR_WIDTH),
                clock,
                revision: signal(0),
                daemon_dir,
                update_phase: signal(if update_supported {
                    UpdatePhase::Idle
                } else {
                    UpdatePhase::Unsupported
                }),
                update_info: signal(None),
                update_target,
                update_can_install,
                current_version,
                folder_drop_preview: signal(None),
                folder_drop_leave_gen: std::cell::Cell::new(0),
                workspace_drop_notice: signal(None),
                workspace_drop_notice_gen: std::cell::Cell::new(0),
                folder_drop_open_queue: std::sync::Arc::new(tokio::sync::Mutex::new(())),
                composer_focus_request: signal(None),
                daemon_error: signal(None),
            }),
        };
        if let Err(error) = store.connect_initial() {
            eprintln!("peno desktop: cannot connect daemon: {error}");
            store.daemon_error_signal().set(Some(error));
        }
        if update_supported {
            store.check_updates(true);
        }
        set_interval(Duration::from_secs(1), move || clock.set(Instant::now()));
        store
    }

    fn connect_initial(&self) -> Result<(), String> {
        let dir = self.inner.with(|inner| inner.daemon_dir.clone());
        let mut reader = connect_verified_daemon_blocking(&dir, Duration::from_secs(10), true)?;
        {
            let stream = reader.get_mut();
            write_frame(stream, &DesktopMessage::Subscribe).map_err(|error| error.to_string())?;
        }
        let initial = loop {
            match read_frame(&mut reader).map_err(|error| error.to_string())? {
                Some(ServerMessage::State { snapshot }) => break snapshot,
                Some(_) => continue,
                None => return Err("daemon closed before initial snapshot".to_owned()),
            }
        };
        reader
            .get_mut()
            .set_read_timeout(None)
            .map_err(|error| error.to_string())?;
        self.apply_daemon_snapshot(initial);
        self.daemon_error_signal().set(None);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<DaemonStateSnapshot>();
        std::thread::Builder::new()
            .name("peno-daemon-client".to_owned())
            .spawn(move || {
                loop {
                    match read_frame(&mut reader) {
                        Ok(Some(ServerMessage::State { snapshot })) => {
                            if tx.send(snapshot).is_err() {
                                break;
                            }
                        }
                        Ok(Some(_)) => {}
                        Ok(None) | Err(_) => break,
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        let store = *self;
        spawn(async move {
            let mut rx = rx;
            while let Some(snapshot) = rx.recv().await {
                store.apply_daemon_snapshot(snapshot);
            }
        });
        Ok(())
    }

    fn call_method(&self, method: &str, args: Value) -> Result<Value, String> {
        let dir = self.inner.with(|inner| inner.daemon_dir.clone());
        let (result, snapshot) = call_method_io(&dir, method, args)?;
        self.apply_daemon_snapshot(snapshot);
        result
    }

    fn call_or_log(&self, method: &str, args: Value) {
        if let Err(error) = self.call_method(method, args) {
            eprintln!("peno-daemon call {method} failed: {error}");
        }
    }

    fn call_bool(&self, method: &str, args: Value) -> bool {
        self.call_method(method, args)
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    fn apply_daemon_snapshot(&self, snapshot: DaemonStateSnapshot) {
        let base = Instant::now();
        // Collect existing session models, keeping their per-session draft and
        // slot expansion signals alive across snapshots.
        let mut existing_sessions: HashMap<SessionId, SessionModel> = HashMap::new();
        let existing_workspaces = self
            .inner
            .with(|inner| inner.workspaces.with_untracked(|list| list.clone()));
        for workspace in &existing_workspaces {
            let sessions = workspace
                .sessions
                .with_untracked(|list| list.iter().map(|entry| entry.model).collect::<Vec<_>>());
            for model in sessions {
                existing_sessions.insert(model.id, model);
            }
        }
        let existing_workspaces_by_id: HashMap<WorkspaceId, WorkspaceModel> = existing_workspaces
            .iter()
            .map(|workspace| (workspace.id, *workspace))
            .collect();

        let mut models: HashMap<SessionId, SessionModel> = HashMap::new();
        for session in snapshot.sessions {
            let DaemonSessionSnapshot {
                id,
                meta,
                items,
                permission,
                attention,
                models: catalog,
                models_loaded,
                permission_modes,
                slash_commands,
                stats,
                effort,
                effort_by_model,
                title_pending,
                active_output,
                queued: _,
                queue,
                queue_paused,
                can_steer,
                steering_id,
                history_loading: _,
            } = session;
            let meta = convert_meta(meta);
            let converted_permission = permission.map(|pending| PendingPermission {
                request_id: pending.request_id,
                raw_id: pending.raw_id,
                tool_name: pending.tool_name,
                summary: pending.summary,
                input: pending.input,
                tool_use_id: pending.tool_use_id,
                options: pending.options,
                kind: match pending.kind {
                    peno_daemon::state::PermissionKind::Approval => PermissionKind::Approval,
                    peno_daemon::state::PermissionKind::Question => PermissionKind::Question,
                },
                multi_select: pending.multi_select,
                header: pending.header,
                question_index: pending.question_index,
                question_total: pending.question_total,
            });
            let model = if let Some(existing) = existing_sessions.remove(&id) {
                // Preserve the locally composed draft title for unsent drafts.
                let mut meta = meta;
                let preserve_title = existing.meta.with_untracked(|old| {
                    old.draft
                        && old.title_source == TitleSource::Default
                        && !existing.draft.with_untracked(ComposerDraft::is_empty)
                });
                if preserve_title {
                    let old = existing.meta.get_untracked();
                    meta.title = old.title;
                    meta.title_source = old.title_source;
                    meta.title_stage = old.title_stage;
                }
                set_if_changed(existing.meta, meta);
                set_if_changed(existing.permission, converted_permission);
                set_if_changed(existing.attention, attention);
                set_if_changed(existing.models, catalog);
                set_if_changed(existing.models_loaded, models_loaded);
                set_if_changed(existing.permission_modes, permission_modes);
                set_if_changed(existing.slash_commands, slash_commands);
                set_if_changed(existing.stats, convert_stats(stats));
                set_if_changed(existing.effort, effort);
                set_if_changed(existing.effort_by_model, effort_by_model);
                set_if_changed(existing.title_pending, title_pending);
                set_if_changed(existing.active_output, active_output);
                set_if_changed(existing.queue, queue);
                set_if_changed(existing.queue_paused, queue_paused);
                set_if_changed(existing.can_steer, can_steer);
                set_if_changed(existing.steering_id, steering_id);
                existing
            } else {
                self.owner.run(|| SessionModel {
                    id,
                    meta: signal(meta),
                    items: signal(Vec::new()),
                    permission: signal(converted_permission),
                    attention: signal(attention),
                    models: signal(catalog),
                    models_loaded: signal(models_loaded),
                    permission_modes: signal(permission_modes),
                    draft: signal(ComposerDraft::default()),
                    slash_commands: signal(slash_commands),
                    stats: signal(convert_stats(stats)),
                    effort: signal(effort),
                    effort_by_model: signal(effort_by_model),
                    title_pending: signal(title_pending),
                    active_output: signal(active_output),
                    queue: signal(queue),
                    queue_paused: signal(queue_paused),
                    can_steer: signal(can_steer),
                    steering_id: signal(steering_id),
                })
            };
            reconcile_items(self.owner, model, items, base);
            models.insert(id, model);
        }

        let mut next_workspaces = Vec::with_capacity(snapshot.workspaces.len());
        for workspace in snapshot.workspaces {
            let DaemonWorkspaceSnapshot {
                id,
                path,
                bot_owner,
                sessions,
                active,
                git,
                icon,
                name,
                collapsed,
            } = workspace;
            let entries = sessions
                .into_iter()
                .filter_map(|session_id| {
                    models.get(&session_id).copied().map(|model| SessionEntry {
                        id: session_id,
                        model,
                    })
                })
                .collect::<Vec<_>>();
            let checkout = git.map(convert_checkout);
            let icon = WorkspaceIcon::from_persisted(icon.as_deref());
            let workspace = if let Some(workspace) = existing_workspaces_by_id.get(&id).copied() {
                set_if_changed(workspace.path, SharedString::from(path));
                set_if_changed(workspace.sessions, entries);
                set_if_changed(workspace.active, active);
                set_if_changed(workspace.git, checkout);
                set_if_changed(workspace.icon, icon);
                set_if_changed(workspace.name, name.map(SharedString::from));
                set_if_changed(workspace.collapsed, collapsed);
                workspace
            } else {
                self.owner.run(|| WorkspaceModel {
                    id,
                    path: signal(SharedString::from(path)),
                    bot_owner,
                    sessions: signal(entries),
                    active: signal(active),
                    git: signal(checkout),
                    icon: signal(icon),
                    name: signal(name.map(SharedString::from)),
                    collapsed: signal(collapsed),
                })
            };
            next_workspaces.push(workspace);
        }
        set_if_changed(self.inner.with(|inner| inner.workspaces), next_workspaces);
        {
            let active = self.inner.with(|inner| inner.active_workspace);
            let candidate = snapshot.active_workspace;
            let valid = candidate.filter(|&index| {
                self.inner
                    .with(|inner| inner.workspaces.with_untracked(|list| index < list.len()))
            });
            set_if_changed(active, valid);
        }

        let agents = snapshot
            .agents
            .into_iter()
            .map(convert_agent_status)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.agents), agents);
        set_if_changed(
            self.inner.with(|inner| inner.default_agent),
            snapshot.default_agent,
        );
        set_if_changed(
            self.inner.with(|inner| inner.default_models),
            snapshot.default_models.into_iter().collect(),
        );
        set_if_changed(
            self.inner.with(|inner| inner.agent_launch),
            snapshot.agent_launch.into_iter().collect(),
        );
        let catalogs = snapshot
            .agent_models
            .into_iter()
            .map(|(kind, catalog)| (kind, convert_catalog(catalog)))
            .collect();
        set_if_changed(self.inner.with(|inner| inner.agent_models), catalogs);
        let automations: Vec<Automation> = snapshot
            .automations
            .into_iter()
            .map(convert_serde)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.automations), automations);
        let runs: Vec<AutomationRun> = snapshot
            .automation_runs
            .into_iter()
            .map(convert_serde)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.automation_runs), runs);
        let bots: Vec<Bot> = snapshot.bots.into_iter().map(convert_serde).collect();
        set_if_changed(self.inner.with(|inner| inner.bots), bots);
        set_if_changed(self.inner.with(|inner| inner.quotas), snapshot.quotas);
        let quota_enabled_providers = snapshot
            .quota_enabled_providers
            .iter()
            .filter_map(|name| ProviderKind::from_name(name))
            .collect();
        set_if_changed(
            self.inner.with(|inner| inner.quota_enabled_providers),
            quota_enabled_providers,
        );

        let revision = self.inner.with(|inner| inner.revision);
        revision.update(|value| *value = value.wrapping_add(1));
        let theme = ThemePreference::from_name(&snapshot.theme).unwrap_or(ThemePreference::System);
        let theme_signal = self.inner.with(|inner| inner.theme);
        if theme_signal.with_untracked(|current| *current != theme) {
            theme_signal.set(theme);
            set_color_scheme(theme.appearance());
        }
        let language =
            LanguagePreference::from_name(&snapshot.language).unwrap_or(LanguagePreference::Auto);
        let language_signal = self.inner.with(|inner| inner.language);
        if language_signal.with_untracked(|current| *current != language) {
            language_signal.set(language);
            apply_language(language);
        }
        set_if_changed(
            self.inner.with(|inner| inner.auto_title_summary),
            snapshot.auto_title_summary,
        );
        set_if_changed(
            self.inner.with(|inner| inner.follow_up_behavior),
            snapshot.follow_up_behavior,
        );
        set_if_changed(
            self.inner.with(|inner| inner.prevent_sleep),
            snapshot.prevent_sleep,
        );
        set_if_changed(
            self.inner.with(|inner| inner.lan_access),
            snapshot.lan_access,
        );
        set_if_changed(
            self.inner.with(|inner| inner.http_proxy),
            snapshot.http_proxy,
        );
        set_if_changed(
            self.inner.with(|inner| inner.http_proxy_bypass),
            snapshot.http_proxy_bypass,
        );
        set_if_changed(
            self.inner.with(|inner| inner.sidebar_width),
            clamp_sidebar_width(snapshot.sidebar_width),
        );
    }

    pub fn daemon_dir(&self) -> PathBuf {
        self.inner.with(|inner| inner.daemon_dir.clone())
    }

    pub fn daemon_error_signal(&self) -> Signal<Option<String>> {
        self.inner.with(|inner| inner.daemon_error)
    }

    pub fn restart_desktop(&self) {
        let daemon_dir = self.daemon_dir();
        let owner = self.owner;
        owner.run(|| {
            spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    peno_daemon::local::shutdown_blocking(&daemon_dir);
                })
                .await;
                nsh_core::element::desktop::restart();
            });
        });
    }

    pub fn update_phase_signal(&self) -> Signal<UpdatePhase> {
        self.inner.with(|inner| inner.update_phase)
    }

    pub fn update_info_signal(&self) -> Signal<Option<UpdateInfo>> {
        self.inner.with(|inner| inner.update_info)
    }

    pub fn current_version(&self) -> Option<String> {
        self.inner.with(|inner| inner.current_version.clone())
    }

    pub fn update_can_install(&self) -> bool {
        self.inner.with(|inner| inner.update_can_install)
    }

    pub fn has_running_sessions(&self) -> bool {
        self.workspaces_signal().with(|workspaces| {
            workspaces.iter().any(|workspace| {
                workspace.sessions.with(|sessions| {
                    sessions.iter().any(|entry| {
                        entry
                            .model
                            .meta
                            .with(|meta| meta.status != SessionStatus::Idle)
                    })
                })
            })
        })
    }

    pub fn check_for_updates(&self) {
        self.check_updates(false);
    }

    fn check_updates(&self, quiet: bool) {
        let Some(target) = self.inner.with(|inner| inner.update_target.clone()) else {
            return;
        };
        let phase = self.update_phase_signal();
        if phase.get().is_busy() {
            return;
        }
        let info = self.update_info_signal();
        phase.set(UpdatePhase::Checking);
        let owner = self.owner;
        owner.run(|| {
            spawn(async move {
                let result = tokio::task::spawn_blocking(move || target.check()).await;
                let outcome = match result {
                    Ok(result) => result,
                    Err(error) => Err(format!("update task failed: {error}")),
                };
                match outcome {
                    Ok(Some(available)) => {
                        info.set(Some(available));
                        phase.set(UpdatePhase::Available);
                    }
                    Ok(None) => {
                        info.set(None);
                        phase.set(UpdatePhase::UpToDate);
                    }
                    Err(error) => {
                        if quiet {
                            eprintln!("peno desktop: update check failed: {error}");
                            phase.set(UpdatePhase::Idle);
                        } else {
                            phase.set(UpdatePhase::Failed(error));
                        }
                    }
                }
            });
        });
    }

    pub fn install_update(&self) {
        if self.has_running_sessions() {
            return;
        }
        let phase = self.update_phase_signal();
        if !matches!(phase.get(), UpdatePhase::Available) {
            return;
        }
        let Some(info) = self.update_info_signal().get() else {
            return;
        };
        let Some(target) = self.inner.with(|inner| inner.update_target.clone()) else {
            return;
        };
        if !self.update_can_install() {
            phase.set(UpdatePhase::Failed(
                "the app's location is not writable".to_owned(),
            ));
            return;
        }
        phase.set(UpdatePhase::Downloading {
            received: 0,
            total: info.size,
        });
        let owner = self.owner;
        let daemon_dir = self.daemon_dir();
        owner.run(|| {
            spawn(async move {
                let (sender, mut receiver) =
                    tokio::sync::mpsc::unbounded_channel::<UpdateProgress>();
                let task_target = target.clone();
                let task_info = info.clone();
                let task = tokio::task::spawn_blocking(move || {
                    task_target.install(&task_info, |progress| {
                        let _ = sender.send(progress);
                    })
                });
                while let Some(progress) = receiver.recv().await {
                    match progress {
                        UpdateProgress::Download { received, total } => {
                            phase.set(UpdatePhase::Downloading { received, total });
                        }
                        UpdateProgress::Installing => {
                            phase.set(UpdatePhase::Installing);
                        }
                    }
                }
                let result = match task.await {
                    Ok(result) => result,
                    Err(error) => Err(format!("update task failed: {error}")),
                };
                match result {
                    Ok(()) => {
                        phase.set(UpdatePhase::Restarting);
                        let _ = tokio::task::spawn_blocking(move || {
                            peno_daemon::local::shutdown_blocking(&daemon_dir);
                        })
                        .await;
                        nsh_core::element::desktop::restart();
                    }
                    Err(error) => phase.set(UpdatePhase::Failed(error)),
                }
            });
        });
    }

    pub fn revision_signal(&self) -> Signal<u64> {
        self.inner.with(|inner| inner.revision)
    }

    pub fn clock_signal(&self) -> Signal<Instant> {
        self.inner.with(|inner| inner.clock)
    }

    pub fn workspaces_signal(&self) -> Signal<Vec<WorkspaceModel>> {
        self.inner.with(|inner| inner.workspaces)
    }

    pub fn active_workspace_signal(&self) -> Signal<Option<usize>> {
        self.inner.with(|inner| inner.active_workspace)
    }

    pub fn active_workspace_index_signal(&self) -> Signal<Option<usize>> {
        self.active_workspace_signal()
    }

    pub fn active_workspace_index(&self) -> Option<usize> {
        self.active_workspace_signal().get()
    }

    pub fn active_workspace(&self) -> Option<WorkspaceModel> {
        let index = self.active_workspace_index()?;
        self.workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
    }

    pub fn active_session(&self) -> Option<SessionModel> {
        let workspace = self.active_workspace()?;
        let active = workspace.active.get();
        workspace
            .sessions
            .with_untracked(|list| {
                list.iter()
                    .find(|entry| Some(entry.id) == active)
                    .map(|entry| entry.model)
            })
            .or_else(|| {
                workspace
                    .sessions
                    .with_untracked(|list| list.first().map(|entry| entry.model))
            })
    }

    pub fn active_session_id(&self) -> Option<String> {
        self.active_session()
            .and_then(|model| model.meta.get().session_id)
    }

    pub fn image_preview_signal(&self) -> Signal<Option<ImagePreview>> {
        self.inner.with(|inner| inner.image_preview)
    }

    pub fn open_image_preview(&self, src: impl Into<String>, alt: impl Into<String>) {
        self.image_preview_signal().set(Some(ImagePreview {
            src: src.into(),
            alt: alt.into(),
        }));
    }

    pub fn close_image_preview(&self) {
        self.image_preview_signal().set(None);
    }

    pub fn workspace_by_id(&self, id: WorkspaceId) -> Option<WorkspaceModel> {
        self.workspaces_signal()
            .with_untracked(|list| list.iter().copied().find(|workspace| workspace.id == id))
    }

    pub fn workspace_by_path(&self, path: &str) -> Option<WorkspaceModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .copied()
                .filter(|workspace| workspace.bot_owner.is_none())
                .find(|workspace| workspace.path.with_untracked(|p| p.as_ref() == path))
        })
    }

    pub fn session_cwd(&self, session_id: SessionId) -> Option<PathBuf> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter().find_map(|workspace| {
                workspace
                    .sessions
                    .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
                    .then(|| PathBuf::from(workspace.path.get_untracked().as_ref()))
            })
        })
    }

    pub fn open_folder_dialog(&self) {
        let store = *self;
        spawn(async move {
            if let Ok(Some(path)) = file_dialog()
                .title(if crate::i18n::chinese() {
                    "选择项目文件夹"
                } else {
                    "Choose Project Folder"
                })
                .open_folder()
                .await
            {
                store.add_workspace(path);
            }
        });
    }

    pub fn add_workspace(&self, path: PathBuf) {
        self.spawn_add_workspace(path, |_, result| {
            if let Err(error) = result {
                eprintln!("peno-daemon call add_workspace failed: {error}");
            }
        });
    }

    pub(crate) fn folder_drop_preview_signal(&self) -> Signal<Option<FolderDropPreview>> {
        self.inner.with(|inner| inner.folder_drop_preview)
    }

    pub(crate) fn folder_drop_blocked(&self) -> bool {
        self.image_preview_signal().get_untracked().is_some()
            || self.workspace_settings_signal().get_untracked().is_some()
            || self.bot_settings_signal().get_untracked().is_some()
    }

    pub(crate) fn set_folder_drop_preview(&self, preview: Option<FolderDropPreview>) {
        self.bump_folder_drop_leave_gen();
        let next = if preview.is_some() && self.folder_drop_blocked() {
            None
        } else {
            preview
        };
        set_if_changed(self.folder_drop_preview_signal(), next);
    }

    pub(crate) fn clear_folder_drop_preview(&self) {
        self.bump_folder_drop_leave_gen();
        let signal = self.folder_drop_preview_signal();
        if signal.get_untracked().is_some() {
            signal.set(None);
        }
    }

    pub(crate) fn schedule_folder_drop_leave(&self) {
        let generation = self.bump_folder_drop_leave_gen();
        let store = *self;
        drop(set_timeout(Duration::from_millis(60), move || {
            if store.folder_drop_leave_gen() == generation {
                store.clear_folder_drop_preview();
            }
        }));
    }

    fn folder_drop_leave_gen(&self) -> u64 {
        self.inner.with(|inner| inner.folder_drop_leave_gen.get())
    }

    fn bump_folder_drop_leave_gen(&self) -> u64 {
        self.inner.with(|inner| {
            let next = inner.folder_drop_leave_gen.get().wrapping_add(1);
            inner.folder_drop_leave_gen.set(next);
            next
        })
    }

    pub(crate) fn workspace_drop_notice_signal(&self) -> Signal<Option<String>> {
        self.inner.with(|inner| inner.workspace_drop_notice)
    }

    pub(crate) fn show_workspace_drop_notice(&self, message: String) {
        let generation = self.bump_workspace_drop_notice_gen();
        self.workspace_drop_notice_signal().set(Some(message));
        let store = *self;
        drop(set_timeout(Duration::from_secs(4), move || {
            if store.workspace_drop_notice_gen() == generation {
                store.dismiss_workspace_drop_notice();
            }
        }));
    }

    pub(crate) fn dismiss_workspace_drop_notice(&self) {
        self.bump_workspace_drop_notice_gen();
        let signal = self.workspace_drop_notice_signal();
        if signal.get_untracked().is_some() {
            signal.set(None);
        }
    }

    fn workspace_drop_notice_gen(&self) -> u64 {
        self.inner
            .with(|inner| inner.workspace_drop_notice_gen.get())
    }

    fn bump_workspace_drop_notice_gen(&self) -> u64 {
        self.inner.with(|inner| {
            let next = inner.workspace_drop_notice_gen.get().wrapping_add(1);
            inner.workspace_drop_notice_gen.set(next);
            next
        })
    }

    pub(crate) fn composer_focus_request_signal(&self) -> Signal<Option<(u64, u32)>> {
        self.inner.with(|inner| inner.composer_focus_request)
    }

    pub(crate) fn request_composer_focus(&self, caret: u32) {
        self.composer_focus_request_signal().update(|request| {
            let next_gen = request
                .map(|(generation, _)| generation)
                .unwrap_or(0)
                .wrapping_add(1);
            *request = Some((next_gen, caret));
        });
    }

    pub(crate) fn open_dropped_workspace(
        &self,
        path: PathBuf,
        completion: impl FnOnce(Result<bool, String>) + 'static,
    ) {
        self.spawn_add_workspace(path, move |_, result| completion(result));
    }

    fn spawn_add_workspace(
        &self,
        path: PathBuf,
        completion: impl FnOnce(Store, Result<bool, String>) + 'static,
    ) {
        let store = *self;
        let dir = self.inner.with(|inner| inner.daemon_dir.clone());
        let queue = self
            .inner
            .with(|inner| inner.folder_drop_open_queue.clone());
        let owner = self.owner;
        owner.run(move || {
            spawn(async move {
                let _guard = queue.lock().await;
                let outcome = call_method_async(
                    dir,
                    "add_workspace".to_owned(),
                    json!({ "path": path.to_string_lossy() }),
                )
                .await;
                let result = match outcome {
                    Ok((Ok(value), snapshot)) => {
                        store.apply_daemon_snapshot(snapshot);
                        let opened = value.as_bool().unwrap_or(true);
                        if opened {
                            store.close_automations();
                            store.close_usage();
                        }
                        Ok(opened)
                    }
                    Ok((Err(error), snapshot)) => {
                        store.apply_daemon_snapshot(snapshot);
                        Err(error)
                    }
                    Err(error) => Err(error),
                };
                completion(store, result);
            });
        });
    }

    pub fn rename_workspace(&self, id: WorkspaceId, name: Option<String>) {
        self.call_or_log("rename_workspace", json!({ "workspace": id, "name": name }));
    }

    pub fn remove_workspace(&self, id: WorkspaceId) {
        if self.workspace_settings_signal().get_untracked() == Some(id) {
            self.close_workspace_settings();
        }
        self.call_or_log("remove_workspace", json!({ "workspace": id }));
    }

    pub fn confirm_remove_workspace(&self, workspace: WorkspaceModel) {
        let name = workspace
            .name
            .with_untracked(|name| name.as_ref().map(|name| name.to_string()))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                let path = workspace.path.get_untracked();
                Path::new(path.as_ref())
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string())
            });
        let store = *self;
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Delete workspace?", "删除工作区？")),
                message: Some(if crate::i18n::chinese() {
                    format!("“{name}”将从侧边栏移除，磁盘上的文件夹不会被删除。")
                } else {
                    format!(
                        "“{name}” will be removed from the sidebar. The folder on disk is not deleted."
                    )
                }),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Delete", "删除"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                store.remove_workspace(workspace.id);
            }
        });
    }

    pub fn set_workspace_collapsed(&self, id: WorkspaceId, collapsed: bool) {
        self.call_or_log(
            "set_workspace_collapsed",
            json!({ "workspace": id, "collapsed": collapsed }),
        );
    }

    pub fn set_all_workspaces_collapsed(&self, collapsed: bool) {
        self.call_or_log(
            "set_all_workspaces_collapsed",
            json!({ "collapsed": collapsed }),
        );
    }

    pub fn any_workspace_expanded(&self) -> bool {
        self.workspaces_signal()
            .get()
            .iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .any(|workspace| !workspace.collapsed.get())
    }

    pub fn set_workspace_icon_builtin(&self, id: WorkspaceId, icon_id: &str) {
        self.call_or_log(
            "set_workspace_icon_builtin",
            json!({ "workspace": id, "icon": icon_id }),
        );
    }

    pub fn set_workspace_icon_from_file(
        &self,
        id: WorkspaceId,
        source: &Path,
    ) -> Result<(), String> {
        self.call_method(
            "set_workspace_icon_from_file",
            json!({ "workspace": id, "path": source.to_string_lossy() }),
        )
        .map(|_| ())
    }

    pub fn clear_workspace_icon(&self, id: WorkspaceId) {
        self.call_or_log("clear_workspace_icon", json!({ "workspace": id }));
    }

    pub fn refresh_git_checkout(&self, workspace: WorkspaceModel) {
        self.call_or_log("refresh_git_checkout", json!({ "workspace": workspace.id }));
    }

    pub fn workspace_github_owner(&self, id: WorkspaceId) -> Option<String> {
        let workspace = self.workspace_by_id(id)?;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        super::git::read_github_owner(&path)
    }

    pub async fn refresh_workspace_icon_from_github(
        &self,
        id: WorkspaceId,
    ) -> Result<bool, String> {
        self.call_method(
            "refresh_workspace_icon_from_github",
            json!({ "workspace": id }),
        )
        .map(|value| value.as_bool().unwrap_or(false))
    }

    pub fn workspace_has_running_agent(&self, workspace: WorkspaceModel) -> bool {
        workspace.sessions.with(|sessions| {
            sessions.iter().any(|entry| {
                entry
                    .model
                    .meta
                    .with(|meta| meta.status != SessionStatus::Idle)
            })
        })
    }

    pub fn workspace_files(&self, workspace: WorkspaceModel) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if let Some(files) = self
            .inner
            .with(|inner| inner.file_index.borrow().get(&path).cloned())
        {
            return files;
        }
        let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
        self.inner.with(|inner| {
            inner.file_index.borrow_mut().insert(path, files.clone());
        });
        files
    }

    pub fn search_workspace_files(&self, workspace: WorkspaceModel, query: &str) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let indexed = self
            .inner
            .with(|inner| inner.file_index.borrow().contains_key(&path));
        if !indexed {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            self.inner.with(|inner| {
                inner.file_index.borrow_mut().insert(path.clone(), files);
            });
        }
        self.inner.with(|inner| {
            inner
                .file_index
                .borrow()
                .get(&path)
                .map(|files| composer::mention_candidates(files, query))
                .unwrap_or_default()
        })
    }

    pub fn agent_skills(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
    ) -> Vec<super::skills::AgentSkill> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let key = (path, kind);
        if let Some(found) = self
            .inner
            .with(|inner| inner.skill_index.borrow().get(&key).cloned())
        {
            return found;
        }
        let found = super::skills::discover_skills(&key.0, kind);
        self.inner.with(|inner| {
            inner.skill_index.borrow_mut().insert(key, found.clone());
        });
        found
    }

    pub fn new_session(&self) {
        self.close_automations();
        self.close_usage();
        self.call_or_log("new_session", json!({}));
    }

    pub fn new_session_in_workspace(&self, workspace: WorkspaceModel) {
        self.close_automations();
        self.close_usage();
        self.call_or_log(
            "new_session_in_workspace",
            json!({ "workspace": workspace.id }),
        );
    }

    pub fn select_in_workspace(&self, workspace: WorkspaceModel, session_id: SessionId) {
        self.close_automations();
        self.close_usage();
        self.call_or_log(
            "select_in_workspace",
            json!({ "workspace": workspace.id, "session": session_id }),
        );
    }

    pub fn focus_session(&self, session_id: SessionId) -> bool {
        let focused = self.call_bool("focus_session", json!({ "session": session_id }));
        if focused {
            self.close_automations();
            self.close_usage();
        }
        focused
    }

    pub fn delete_session_in(&self, workspace: WorkspaceModel, id: SessionId) {
        self.call_or_log(
            "delete_session_in",
            json!({ "workspace": workspace.id, "session": id }),
        );
    }

    pub fn delete_session(&self, id: SessionId) {
        if let Some(workspace) = self.active_workspace() {
            self.delete_session_in(workspace, id);
        }
    }

    pub fn delete_active_session(&self) {
        if let (Some(workspace), Some(session)) = (self.active_workspace(), self.active_session()) {
            self.delete_session_in(workspace, session.id);
        }
    }

    pub fn confirm_delete_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id;
        let title = session.meta.with_untracked(|meta| meta.title.clone());
        let store = *self;
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Delete session?", "删除会话？")),
                message: Some(if crate::i18n::chinese() {
                    format!("“{title}”将被永久删除，此操作无法撤销。")
                } else {
                    format!("“{title}” will be permanently deleted. This cannot be undone.")
                }),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Delete", "删除"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                store.delete_session_in(workspace, session_id);
            }
        });
    }

    pub fn rename_session(&self, workspace: WorkspaceModel, id: SessionId, title: String) {
        self.call_or_log(
            "rename_session",
            json!({ "workspace": workspace.id, "session": id, "title": title }),
        );
    }

    pub fn regenerate_session_title(&self, workspace: WorkspaceModel, id: SessionId) -> bool {
        self.call_bool(
            "regenerate_session_title",
            json!({ "workspace": workspace.id, "session": id }),
        )
    }

    pub fn set_session_pinned(&self, workspace: WorkspaceModel, id: SessionId, pinned: bool) {
        self.call_or_log(
            "set_session_pinned",
            json!({ "workspace": workspace.id, "session": id, "pinned": pinned }),
        );
    }

    pub fn set_session_archived(&self, workspace: WorkspaceModel, id: SessionId, archived: bool) {
        self.call_or_log(
            "set_session_archived",
            json!({ "workspace": workspace.id, "session": id, "archived": archived }),
        );
    }

    pub fn ensure_history_loaded(&self, id: SessionId) {
        self.call_or_log("ensure_history_loaded", json!({ "session": id }));
    }

    pub fn sync_draft_title(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let eligible = model
            .meta
            .with_untracked(|meta| meta.draft && meta.title_source == TitleSource::Default);
        if !eligible {
            return;
        }
        let draft = model.draft.get_untracked();
        // Keep the daemon's copy of draft content in sync so switching away
        // does not discard a nonempty draft as empty.
        self.call_or_log(
            "set_draft",
            json!({ "session": session_id, "draft": draft }),
        );
        let preview = draft_preview_title(&draft);
        if model.meta.with_untracked(|meta| meta.title != preview) {
            model.meta.update(|meta| meta.title = preview);
        }
    }

    pub(super) fn session_model(&self, id: SessionId) -> Option<SessionModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter().find_map(|workspace| {
                workspace.sessions.with_untracked(|sessions| {
                    sessions
                        .iter()
                        .find(|entry| entry.id == id)
                        .map(|entry| entry.model)
                })
            })
        })
    }

    pub fn send_composer(&self) -> SendOutcome {
        self.send_composer_with(None)
    }

    pub fn send_composer_with(&self, mode: Option<SendMode>) -> SendOutcome {
        let Some(session) = self.active_session() else {
            self.new_session();
            return SendOutcome::Handled;
        };
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return SendOutcome::Rejected {
                reason: "empty".into(),
            };
        }
        let mut args = json!({ "draft": draft });
        if let Some(mode) = mode {
            args["mode"] = json!(mode.as_str());
        }
        let outcome = self
            .call_method("send_composer", args)
            .ok()
            .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
            .unwrap_or(SendOutcome::Rejected {
                reason: "not_sent".into(),
            });
        if outcome.consumed() {
            session.draft.update(ComposerDraft::clear);
        }
        outcome
    }

    pub fn withdraw_queued(&self, session_id: SessionId, id: u64) -> Option<ComposerDraft> {
        let value = self
            .call_method(
                "withdraw_queued",
                json!({ "session": session_id, "id": id }),
            )
            .ok()?;
        if value.is_null() {
            return None;
        }
        let draft: peno_daemon::state::QueuedDraft = serde_json::from_value(value).ok()?;
        let caret = draft.text.encode_utf16().count() as u32;
        Some(ComposerDraft {
            text: draft.text,
            caret,
            attachments: draft
                .attachments
                .into_iter()
                .map(composer::Attachment::from_daemon)
                .collect(),
            picked_skill: None,
        })
    }

    pub fn remove_queued(&self, session_id: SessionId, id: u64) -> bool {
        self.call_bool("remove_queued", json!({ "session": session_id, "id": id }))
    }

    pub fn promote_queued(&self, session_id: SessionId, id: u64) -> SendOutcome {
        self.call_method("promote_queued", json!({ "session": session_id, "id": id }))
            .ok()
            .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
            .unwrap_or(SendOutcome::Rejected {
                reason: "not_sent".into(),
            })
    }

    pub fn resume_queue(&self, session_id: SessionId) -> bool {
        self.call_bool("resume_queue", json!({ "session": session_id }))
    }

    pub fn follow_up_behavior_signal(&self) -> Signal<FollowUpBehavior> {
        self.inner.with(|inner| inner.follow_up_behavior)
    }

    pub fn set_follow_up_behavior(&self, behavior: FollowUpBehavior) {
        self.call_or_log(
            "set_follow_up_behavior",
            json!({ "behavior": behavior.as_str() }),
        );
    }

    pub fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_bool(
            "send_message",
            json!({ "session": session_id, "text": text }),
        )
    }

    pub fn queue_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_bool(
            "queue_message",
            json!({ "session": session_id, "text": text }),
        )
    }

    pub fn stop_active(&self) {
        self.call_or_log("stop_active", json!({}));
    }

    pub fn stop_session(&self, session_id: SessionId) {
        self.call_or_log("stop_session", json!({ "session": session_id }));
    }

    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let args = match decision {
            PermissionDecision::AllowOnce => {
                json!({ "session": session_id, "decision": "allow_once" })
            }
            PermissionDecision::AllowAlways => {
                json!({ "session": session_id, "decision": "allow_always" })
            }
            PermissionDecision::Deny => json!({ "session": session_id, "decision": "deny" }),
            PermissionDecision::Select(options) => {
                json!({ "session": session_id, "decision": "select", "options": options })
            }
        };
        self.call_or_log("respond_permission", args);
    }

    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model
            .permission_modes
            .with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(tr("Enable Full access?", "开启完全访问？")),
                    message: Some(tr(
                        "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks.",
                        "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。",
                    )),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: tr("Enable Full access", "开启完全访问"),
                            style: DialogButtonStyle::Destructive,
                        },
                    ],
                    cancelable: true,
                    sheet: false,
                    input: None,
                })
                .await;
                if answer.index == 1 {
                    store.set_session_permission_mode(session_id, PermissionMode::FullAccess);
                }
            });
        });
    }

    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        self.call_or_log(
            "set_session_permission_mode",
            json!({ "session": session_id, "mode": mode.as_str() }),
        );
    }

    pub fn set_session_model(&self, session_id: SessionId, chosen: ModelInfo) {
        self.call_or_log(
            "set_session_model",
            json!({ "session": session_id, "model": chosen }),
        );
    }

    pub fn set_session_model_effort(
        &self,
        session_id: SessionId,
        chosen: ModelInfo,
        effort: Option<String>,
    ) {
        self.call_or_log(
            "set_session_model_effort",
            json!({ "session": session_id, "model": chosen, "effort": effort }),
        );
    }

    pub fn set_session_effort(&self, session_id: SessionId, effort: Option<String>) {
        self.call_or_log(
            "set_session_effort",
            json!({ "session": session_id, "effort": effort }),
        );
    }

    pub fn set_session_provider(&self, session_id: SessionId, kind: ProviderKind) {
        self.call_or_log(
            "set_session_provider",
            json!({ "session": session_id, "provider": kind }),
        );
    }

    pub fn ensure_models_loaded(&self, session_id: SessionId) {
        self.call_or_log("ensure_models_loaded", json!({ "session": session_id }));
    }

    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        self.call_or_log("ensure_agent_models_loaded", json!({ "provider": kind }));
    }

    pub fn ensure_agent_model_efforts_loaded(&self, kind: ProviderKind, model: &ModelInfo) {
        self.call_or_log(
            "ensure_agent_model_efforts_loaded",
            json!({ "provider": kind, "model": model }),
        );
    }

    pub fn on_window_focus(&self, focused: bool) {
        if !focused {
            return;
        }
        self.inner.with(|inner| {
            inner.file_index.borrow_mut().clear();
            inner.skill_index.borrow_mut().clear();
        });
        if let Some(workspace) = self.active_workspace() {
            self.refresh_git_checkout(workspace);
        }
        self.call_or_log("on_window_focus", json!({ "focused": true }));
    }

    pub fn agents_signal(&self) -> Signal<Vec<AgentStatus>> {
        self.inner.with(|inner| inner.agents)
    }

    pub fn settings_open_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.settings_open)
    }

    pub fn default_agent_signal(&self) -> Signal<Option<ProviderKind>> {
        self.inner.with(|inner| inner.default_agent)
    }

    pub fn default_models_signal(&self) -> Signal<HashMap<ProviderKind, ModelInfo>> {
        self.inner.with(|inner| inner.default_models)
    }

    pub fn agent_launch_signal(&self) -> Signal<HashMap<ProviderKind, LaunchConfig>> {
        self.inner.with(|inner| inner.agent_launch)
    }

    pub fn agent_launch_config(&self, kind: ProviderKind) -> LaunchConfig {
        self.agent_launch_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_agent_launch_command(&self, kind: ProviderKind, command: String) {
        self.call_or_log(
            "set_agent_launch_command",
            json!({ "provider": kind, "value": command }),
        );
    }

    pub fn set_agent_launch_arguments(&self, kind: ProviderKind, arguments: String) {
        self.call_or_log(
            "set_agent_launch_arguments",
            json!({ "provider": kind, "value": arguments }),
        );
    }

    pub fn set_agent_launch_env(&self, kind: ProviderKind, env: String) {
        self.call_or_log(
            "set_agent_launch_env",
            json!({ "provider": kind, "value": env }),
        );
    }

    pub fn set_agent_launch_effort(&self, kind: ProviderKind, effort: String) {
        self.call_or_log(
            "set_agent_launch_effort",
            json!({ "provider": kind, "value": effort }),
        );
    }

    pub fn agent_default_effort(&self, kind: ProviderKind) -> Option<String> {
        let effort = self.agent_launch_config(kind).effort;
        let trimmed = effort.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub fn agent_model_effort_options(
        &self,
        kind: ProviderKind,
        model: Option<&ModelInfo>,
    ) -> Vec<EffortOption> {
        if let Some(model) = model
            && !model.reasoning_efforts.is_empty()
        {
            return model.reasoning_efforts.clone();
        }
        if kind == ProviderKind::Codex {
            if let Some(model) = model {
                return model.reasoning_efforts.clone();
            }
            let catalog = self.agent_model_catalog(kind);
            let default_model = self
                .default_model_for(kind)
                .map(|configured| {
                    catalog
                        .models
                        .iter()
                        .find(|option| configured.same_model(option))
                        .cloned()
                        .unwrap_or(configured)
                })
                .or_else(|| {
                    catalog
                        .models
                        .iter()
                        .find(|model| model.is_default)
                        .cloned()
                });
            return default_model
                .map(|model| model.reasoning_efforts)
                .or_else(|| {
                    catalog
                        .models
                        .into_iter()
                        .find(|model| !model.reasoning_efforts.is_empty())
                        .map(|model| model.reasoning_efforts)
                })
                .unwrap_or_default();
        }
        let provider_options = provider::provider(kind).default_effort_state().options;
        let catalog = self.agent_model_catalog(kind);
        if provider::provider(kind).effort_tracks_model_config() {
            if let Some(model) = model {
                if let Some(options) = catalog
                    .model_efforts
                    .get(&model.key())
                    .and_then(|entry| entry.as_ref())
                {
                    return options.clone();
                }
                if catalog
                    .models
                    .iter()
                    .any(|option| option.is_default && model.same_model(option))
                {
                    return catalog.efforts;
                }
                return Vec::new();
            }
            return catalog.efforts;
        }
        if !catalog.efforts.is_empty() && kind != ProviderKind::Claude {
            return catalog.efforts;
        }
        if !provider_options.is_empty() {
            return provider_options;
        }
        if !catalog.efforts.is_empty() {
            return catalog.efforts;
        }
        let default_model = self
            .default_model_for(kind)
            .map(|configured| {
                catalog
                    .models
                    .iter()
                    .find(|option| configured.same_model(option))
                    .cloned()
                    .unwrap_or(configured)
            })
            .or_else(|| {
                catalog
                    .models
                    .iter()
                    .find(|model| model.is_default)
                    .cloned()
            });
        if let Some(model) = default_model
            && !model.reasoning_efforts.is_empty()
        {
            return model.reasoning_efforts;
        }
        catalog
            .models
            .into_iter()
            .find(|model| !model.reasoning_efforts.is_empty())
            .map(|model| model.reasoning_efforts)
            .unwrap_or_default()
    }

    pub fn agent_model_effort_options_known(
        &self,
        kind: ProviderKind,
        model: Option<&ModelInfo>,
    ) -> bool {
        if model.is_some_and(|model| !model.reasoning_efforts.is_empty()) {
            return true;
        }
        if kind == ProviderKind::Codex {
            return model.is_some()
                || self.default_model_for(kind).is_some()
                || self.agent_model_catalog(kind).loaded;
        }
        if matches!(kind, ProviderKind::Claude | ProviderKind::Pi) {
            return true;
        }
        let catalog = self.agent_model_catalog(kind);
        if provider::provider(kind).effort_tracks_model_config() {
            return match model {
                Some(model) => {
                    catalog
                        .model_efforts
                        .get(&model.key())
                        .is_some_and(|entry| entry.is_some())
                        || catalog
                            .models
                            .iter()
                            .any(|option| option.is_default && model.same_model(option))
                }
                None => catalog.loaded,
            };
        }
        if model.is_none() && self.default_model_for(kind).is_some() {
            return true;
        }
        catalog.loaded || !catalog.efforts.is_empty()
    }

    pub fn agent_launch_effort_options(&self, kind: ProviderKind) -> Vec<EffortOption> {
        self.agent_model_effort_options(kind, None)
    }

    pub fn agent_models_signal(&self) -> Signal<HashMap<ProviderKind, AgentModelCatalog>> {
        self.inner.with(|inner| inner.agent_models)
    }

    pub fn default_model_for(&self, kind: ProviderKind) -> Option<ModelInfo> {
        self.default_models_signal().get().get(&kind).cloned()
    }

    pub fn agent_model_catalog(&self, kind: ProviderKind) -> AgentModelCatalog {
        self.agent_models_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_default_model(&self, kind: ProviderKind, model: Option<ModelInfo>) {
        self.call_or_log(
            "set_default_model",
            json!({ "provider": kind, "model": model }),
        );
    }

    pub fn theme_signal(&self) -> Signal<ThemePreference> {
        self.inner.with(|inner| inner.theme)
    }

    pub fn language_signal(&self) -> Signal<LanguagePreference> {
        self.inner.with(|inner| inner.language)
    }

    pub fn auto_title_summary_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.auto_title_summary)
    }

    pub fn prevent_sleep_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.prevent_sleep)
    }

    pub fn lan_access_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.lan_access)
    }

    pub fn http_proxy_signal(&self) -> Signal<String> {
        self.inner.with(|inner| inner.http_proxy)
    }

    pub fn http_proxy_bypass_signal(&self) -> Signal<String> {
        self.inner.with(|inner| inner.http_proxy_bypass)
    }

    pub fn sidebar_width_signal(&self) -> Signal<f32> {
        self.inner.with(|inner| inner.sidebar_width)
    }

    pub fn set_auto_title_summary(&self, enabled: bool) {
        self.call_or_log("set_auto_title_summary", json!({ "enabled": enabled }));
    }

    pub fn set_prevent_sleep(&self, enabled: bool) {
        self.call_or_log("set_prevent_sleep", json!({ "enabled": enabled }));
    }

    pub fn set_lan_access(&self, enabled: bool) {
        self.call_or_log("set_lan_access", json!({ "enabled": enabled }));
    }

    pub fn set_http_proxy(&self, value: String) {
        self.call_or_log("set_http_proxy", json!({ "value": value }));
    }

    pub fn set_http_proxy_bypass(&self, value: String) {
        self.call_or_log("set_http_proxy_bypass", json!({ "value": value }));
    }

    pub fn set_sidebar_width(&self, width: f32) {
        let width = clamp_sidebar_width(width);
        self.sidebar_width_signal().set(width);
        self.call_or_log("set_sidebar_width", json!({ "width": width }));
    }

    pub fn voice_language_signal(&self) -> Signal<peno_chat_presentation::speech::SpeechLanguage> {
        self.inner.with(|inner| inner.voice_language)
    }

    pub(crate) fn voice_control(&self) -> crate::ui::composer::voice::VoiceControl {
        let slot = self.inner.with(|inner| inner.voice_control);
        slot.with(|s| {
            if let Some(v) = *s {
                return v;
            }
            let owner = self.owner;
            let vc = owner.run(|| crate::ui::composer::voice::VoiceControl::new());
            *s = Some(vc);
            vc
        })
    }

    pub(crate) fn owner_handle(&self) -> Owner {
        self.owner
    }

    pub fn set_voice_language(&self, pref: peno_chat_presentation::speech::SpeechLanguage) {
        super::voice_prefs::save(pref);
        self.voice_language_signal().set(pref);
    }

    pub fn set_language(&self, language: LanguagePreference) {
        self.call_or_log("set_language", json!({ "language": language.as_str() }));
    }

    pub fn set_theme(&self, theme: ThemePreference) {
        self.call_or_log("set_theme", json!({ "theme": theme.as_str() }));
    }

    pub fn refresh_agents(&self) {
        self.call_or_log("refresh_agents", json!({}));
    }

    pub fn toggle_agent(&self, kind: ProviderKind) {
        self.call_or_log("toggle_agent", json!({ "provider": kind }));
    }

    pub fn set_agent_enabled(&self, kind: ProviderKind, enabled: bool) {
        self.call_or_log(
            "set_agent_enabled",
            json!({ "provider": kind, "enabled": enabled }),
        );
    }

    pub fn is_status_selectable(&self, status: &AgentStatus) -> bool {
        status.enabled
            && (status.installed
                || self
                    .agent_launch_signal()
                    .get()
                    .get(&status.kind)
                    .is_some_and(LaunchConfig::has_command))
    }

    pub fn is_agent_available(&self, kind: ProviderKind) -> bool {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && self.is_status_selectable(status))
        })
    }

    pub fn selectable_agents(&self) -> Vec<ProviderKind> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| self.is_status_selectable(status))
                .map(|status| status.kind)
                .collect()
        })
    }

    fn resolve_default_agent(
        available: Vec<ProviderKind>,
        preferred: Option<ProviderKind>,
    ) -> ProviderKind {
        if let Some(preferred) = preferred
            && available.contains(&preferred)
        {
            return preferred;
        }
        if available.contains(&DEFAULT_PROVIDER) {
            DEFAULT_PROVIDER
        } else {
            available.first().copied().unwrap_or(DEFAULT_PROVIDER)
        }
    }

    pub fn effective_default_agent(&self) -> ProviderKind {
        let available: Vec<ProviderKind> = self
            .agents_signal()
            .get()
            .into_iter()
            .filter(|status| self.is_status_selectable(status))
            .map(|status| status.kind)
            .collect();
        let preferred = self.default_agent_signal().get();
        Self::resolve_default_agent(available, preferred)
    }

    pub fn set_default_agent(&self, kind: ProviderKind) {
        self.call_or_log("set_default_agent", json!({ "provider": kind }));
    }

    pub fn settings_tab_signal(&self) -> Signal<SettingsTab> {
        self.inner.with(|inner| inner.settings_tab)
    }

    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
    }

    pub fn open_settings(&self) {
        self.settings_tab_signal().set(SettingsTab::General);
        self.settings_open_signal().set(true);
    }

    pub fn open_settings_at(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
        self.settings_open_signal().set(true);
    }

    pub fn close_settings(&self) {
        self.settings_open_signal().set(false);
        self.settings_tab_signal().set(SettingsTab::General);
    }

    pub fn toggle_settings(&self) {
        let open = self.settings_open_signal().with_untracked(|open| *open);
        if open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }

    pub fn session_rename_request_signal(&self) -> Signal<Option<SessionId>> {
        self.inner.with(|inner| inner.session_rename_request)
    }

    pub fn request_rename_active_session(&self) {
        if let Some(session) = self.active_session() {
            self.session_rename_request_signal().set(Some(session.id));
        }
    }

    pub fn clear_session_rename_request(&self) {
        self.session_rename_request_signal().set(None);
    }

    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.sidebar_search_focus_request)
    }

    pub fn request_sidebar_search_focus(&self) {
        self.sidebar_search_focus_request_signal().set(true);
    }

    pub fn clear_sidebar_search_focus_request(&self) {
        self.sidebar_search_focus_request_signal().set(false);
    }

    pub fn workspace_settings_signal(&self) -> Signal<Option<WorkspaceId>> {
        self.inner.with(|inner| inner.workspace_settings)
    }

    pub fn open_workspace_settings(&self, id: WorkspaceId) {
        self.workspace_settings_signal().set(Some(id));
    }

    pub fn close_workspace_settings(&self) {
        self.workspace_settings_signal().set(None);
    }

    pub fn automations_signal(&self) -> Signal<Vec<Automation>> {
        self.inner.with(|inner| inner.automations)
    }

    pub fn automation_runs_signal(&self) -> Signal<Vec<AutomationRun>> {
        self.inner.with(|inner| inner.automation_runs)
    }

    pub fn automations_open_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.automations_open)
    }

    pub fn quotas_signal(&self) -> Signal<Vec<ProviderQuota>> {
        self.inner.with(|inner| inner.quotas)
    }

    pub fn quota_enabled_providers_signal(&self) -> Signal<Vec<ProviderKind>> {
        self.inner.with(|inner| inner.quota_enabled_providers)
    }

    pub fn usage_open_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.usage_open)
    }

    pub fn open_usage(&self) {
        self.automations_open_signal().set(false);
        self.usage_open_signal().set(true);
    }

    pub fn close_usage(&self) {
        self.usage_open_signal().set(false);
    }

    pub fn toggle_usage(&self) {
        let open = self.usage_open_signal().with_untracked(|open| *open);
        if open {
            self.close_usage();
        } else {
            self.open_usage();
        }
    }

    pub fn refresh_quotas(&self) {
        self.call_or_log("refresh_quotas", json!({}));
    }

    pub fn refresh_provider_quota(&self, provider: ProviderKind) {
        self.call_or_log("refresh_quotas", json!({ "provider": provider }));
    }

    pub fn set_quota_provider_enabled(&self, provider: ProviderKind, enabled: bool) {
        self.call_or_log(
            "set_quota_provider_enabled",
            json!({ "provider": provider, "enabled": enabled }),
        );
    }

    pub fn open_automations(&self) {
        self.usage_open_signal().set(false);
        self.automations_open_signal().set(true);
    }

    pub fn close_automations(&self) {
        self.automations_open_signal().set(false);
    }

    pub fn toggle_automations(&self) {
        let open = self.automations_open_signal().with_untracked(|open| *open);
        if open {
            self.close_automations();
        } else {
            self.open_automations();
        }
    }

    pub fn automation_runs_for(&self, id: u64) -> Vec<AutomationRun> {
        self.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .rev()
                .filter(|run| run.automation_id == id)
                .cloned()
                .collect()
        })
    }

    pub fn create_automation(&self, input: AutomationInput) -> Result<u64, String> {
        let result = self.call_method("create_automation", json!({ "input": input }))?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn update_automation(&self, id: u64, input: AutomationInput) -> Result<(), String> {
        self.call_method("update_automation", json!({ "id": id, "input": input }))
            .map(|_| ())
    }

    pub fn delete_automation(&self, id: u64) {
        self.call_or_log("delete_automation", json!({ "id": id }));
    }

    pub fn set_automation_enabled(&self, id: u64, enabled: bool) {
        self.call_or_log(
            "set_automation_enabled",
            json!({ "id": id, "enabled": enabled }),
        );
    }

    pub fn run_automation_now(&self, id: u64) -> Result<u64, String> {
        let result = self.call_method("run_automation_now", json!({ "id": id }))?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn bots_signal(&self) -> Signal<Vec<Bot>> {
        self.inner.with(|inner| inner.bots)
    }

    pub fn bot(&self, id: BotId) -> Option<Bot> {
        self.bots_signal()
            .with_untracked(|list| list.iter().find(|bot| bot.id == id).cloned())
    }

    pub fn suggested_bot_avatar(&self) -> String {
        self.call_method("suggested_bot_avatar", json!({}))
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "bunny".to_owned())
    }

    pub fn bot_settings_signal(&self) -> Signal<Option<BotSettingsTarget>> {
        self.inner.with(|inner| inner.bot_settings)
    }

    pub fn open_new_bot(&self) {
        self.bot_settings_signal().set(Some(BotSettingsTarget::New));
    }

    pub fn open_bot_settings(&self, id: BotId) {
        if self.bot(id).is_some() {
            self.bot_settings_signal()
                .set(Some(BotSettingsTarget::Bot(id)));
        }
    }

    pub fn close_bot_settings(&self) {
        self.bot_settings_signal().set(None);
    }

    pub fn bot_docs(&self, id: BotId) -> (String, String) {
        self.call_method("bot_docs", json!({ "id": id }))
            .ok()
            .and_then(|value| serde_json::from_value::<(String, String)>(value).ok())
            .unwrap_or_default()
    }

    pub fn save_bot(&self, id: Option<BotId>, input: &BotInput) -> Result<BotId, String> {
        let result = self.call_method("save_bot", json!({ "id": id, "input": input }))?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn delete_bot(&self, id: BotId) {
        self.call_or_log("delete_bot", json!({ "id": id }));
    }

    pub fn open_bot(&self, bot_id: BotId) -> bool {
        self.call_bool("open_bot", json!({ "id": bot_id }))
    }

    pub fn bot_sessions(&self, bot_id: BotId) -> Vec<BotSessionRef> {
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().copied().enumerate().collect::<Vec<_>>());
        let mut chats = Vec::new();
        for (workspace_index, workspace) in workspaces {
            let entries = workspace.sessions.with_untracked(|list| list.clone());
            for entry in entries {
                let (is_bot, home, archived) = entry.model.meta.with_untracked(|meta| {
                    (meta.bot_id == Some(bot_id), meta.bot_home, meta.archived)
                });
                if is_bot && !archived {
                    chats.push(BotSessionRef {
                        workspace,
                        workspace_index,
                        entry,
                        home,
                    });
                }
            }
        }
        chats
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

#[cfg(test)]
mod tests {
    use super::*;
    use peno_daemon::state::snapshot::StateSnapshot;

    fn empty_snapshot() -> StateSnapshot {
        StateSnapshot {
            workspaces: Vec::new(),
            active_workspace: None,
            sessions: Vec::new(),
            agents: Vec::new(),
            default_agent: None,
            default_models: Vec::new(),
            agent_launch: Vec::new(),
            agent_models: Vec::new(),
            automations: Vec::new(),
            automation_runs: Vec::new(),
            bots: Vec::new(),
            theme: "system".to_owned(),
            language: "auto".to_owned(),
            auto_title_summary: false,
            prevent_sleep: false,
            lan_access: false,
            http_proxy: String::new(),
            http_proxy_bypass: String::new(),
            quotas: Vec::new(),
            quota_enabled_providers: Vec::new(),
            sidebar_width: 240.0,
            follow_up_behavior: FollowUpBehavior::Queue,
        }
    }

    fn read_client_line(reader: &mut BufReader<TcpStream>) -> DesktopMessage {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read client frame");
        assert!(!line.is_empty(), "client closed connection early");
        serde_json::from_str(&line).expect("valid desktop message")
    }

    #[test]
    fn stale_daemon_is_replaced_during_debug_handshake() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stale daemon");
        let port = listener.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!(
            "peno-stale-daemon-test-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(peno_daemon::state::ENDPOINT_FILE),
            serde_json::to_string(&serde_json::json!({
                "port": port,
                "token": "stale-token",
                "pid": std::process::id()
            }))
            .unwrap(),
        )
        .unwrap();
        let server_dir = dir.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept stale daemon client");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let hello = read_client_line(&mut reader);
            assert!(matches!(hello, DesktopMessage::Hello { token } if token == "stale-token"));
            write_frame(
                &mut stream,
                &ServerMessage::Welcome {
                    saved_address: None,
                    build: Some("stale-build".to_owned()),
                },
            )
            .unwrap();
            drop(stream);
            let (stream, _) = listener.accept().expect("accept shutdown client");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let hello = read_client_line(&mut reader);
            assert!(matches!(hello, DesktopMessage::Hello { token } if token == "stale-token"));
            let shutdown = read_client_line(&mut reader);
            assert!(matches!(shutdown, DesktopMessage::Shutdown));
            std::fs::remove_file(server_dir.join(peno_daemon::state::ENDPOINT_FILE)).unwrap();
            drop(listener);
        });
        let reader = connect_verified_daemon_blocking(&dir, Duration::from_secs(2), true)
            .expect("debug handshake replaces stale daemon");
        drop(reader);
        server.join().unwrap();
        peno_daemon::local::shutdown_blocking(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn call_method_async_does_not_block_executor_thread() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fake daemon");
        let port = listener.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!(
            "peno-async-call-test-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(peno_daemon::state::ENDPOINT_FILE),
            serde_json::to_string(&serde_json::json!({
                "port": port,
                "token": "test-token",
                "pid": std::process::id()
            }))
            .unwrap(),
        )
        .unwrap();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept connection");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let hello = read_client_line(&mut reader);
            assert!(matches!(hello, DesktopMessage::Hello { token } if token == "test-token"));
            write_frame(
                &mut stream,
                &ServerMessage::Welcome {
                    saved_address: None,
                    build: Some(peno_daemon::local::BUILD_ID.to_owned()),
                },
            )
            .unwrap();
            let _env = read_client_line(&mut reader);
            let call = read_client_line(&mut reader);
            assert!(
                matches!(call, DesktopMessage::Call { method, .. } if method == "add_workspace")
            );
            std::thread::sleep(Duration::from_millis(600));
            write_frame(
                &mut stream,
                &ServerMessage::CallResult {
                    id: 1,
                    result: Ok(json!(true)),
                    snapshot: empty_snapshot(),
                },
            )
            .unwrap();
        });

        let call_dir = dir.clone();
        let mut future = std::pin::pin!(call_method_async(
            call_dir,
            "add_workspace".to_owned(),
            json!({ "path": "/tmp/example" })
        ));
        let timer = tokio::time::sleep(Duration::from_millis(200));
        tokio::pin!(timer);
        let timer_fired_first = tokio::select! {
            biased;
            _ = &mut timer => true,
            _ = &mut future => false,
        };
        assert!(
            timer_fired_first,
            "executor thread blocked on slow daemon IPC instead of running concurrently"
        );
        let completed = tokio::time::timeout(Duration::from_secs(2), future)
            .await
            .expect("IPC completes after daemon replies")
            .expect("transport succeeds");
        assert_eq!(completed.0, Ok(json!(true)));
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
