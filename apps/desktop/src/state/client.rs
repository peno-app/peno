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

pub(crate) mod install;

static IN_PROCESS_DAEMONS: LazyLock<Mutex<Vec<peno_daemon::local::Background>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT_CALL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Eq)]
struct EnvStamp {
    port: u16,
    pid: u32,
    token: String,
    vars: HashMap<String, String>,
}

fn set_if_changed<T: PartialEq + 'static>(signal: Signal<T>, value: T) {
    if signal.with_untracked(|current| current != &value) {
        signal.set(value);
    }
}

fn in_process_test_daemon_allowed() -> bool {
    cfg!(test)
        || std::env::var_os("NSH_PENO_ALLOW_IN_PROCESS_DAEMON").is_some_and(|value| value == "1")
}

fn connect_daemon(dir: &Path) -> Result<(TcpStream, String), String> {
    match peno_daemon::local::connect_or_spawn_blocking(dir) {
        Ok(found) => Ok(found),
        Err(error) if error.contains("binary not found") && in_process_test_daemon_allowed() => {
            let background = peno_daemon::local::spawn_background(dir.to_path_buf())?;
            IN_PROCESS_DAEMONS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(background);
            peno_daemon::local::connect_or_spawn_blocking(dir)
        }
        Err(error) if error.contains("binary not found") => Err(format!(
            "{error}; the desktop app no longer runs an embedded daemon — start the peno-daemon service first"
        )),
        Err(error) => Err(error),
    }
}

fn resolve_and_migrate_daemon_dir(
    env_override: Option<OsString>,
    canonical_dir: PathBuf,
    legacy_dir: Option<PathBuf>,
) -> PathBuf {
    if let Some(dir) = env_override.filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Err(error) = std::fs::create_dir_all(&canonical_dir) {
        eprintln!(
            "peno desktop: cannot create daemon directory {}: {error}",
            canonical_dir.display()
        );
        return canonical_dir;
    }
    if let Some(legacy_dir) = legacy_dir.filter(|path| path != &canonical_dir)
        && let Err(error) = migrate_legacy_state_files(&legacy_dir, &canonical_dir)
    {
        eprintln!("peno desktop: legacy daemon state migration failed: {error}");
    }
    canonical_dir
}

fn migrate_legacy_state_files(legacy_dir: &Path, canonical_dir: &Path) -> std::io::Result<()> {
    let state_source = legacy_dir.join("state.json");
    let state_target = canonical_dir.join("state.json");
    if !state_source.is_file() || state_target.exists() {
        return Ok(());
    }
    for name in ["state.json", "automations.json", "mobile-settings.json"] {
        let source = legacy_dir.join(name);
        let target = canonical_dir.join(name);
        if !source.is_file() || target.exists() {
            continue;
        }
        if let Err(error) = peno_daemon::private_file::write_new(&target, &std::fs::read(source)?)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(error);
        }
    }
    Ok(())
}

struct ReconnectBackoff {
    initial: Duration,
    current: Duration,
    max: Duration,
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        let initial = Duration::from_millis(200);
        Self {
            initial,
            current: initial,
            max: Duration::from_millis(4000),
        }
    }
}

impl ReconnectBackoff {
    fn next_delay(&mut self) -> Duration {
        let delay = self.current;
        self.current = (self.current.saturating_mul(2)).min(self.max);
        delay
    }

    fn reset(&mut self) {
        self.current = self.initial;
    }
}

#[derive(Default)]
pub(crate) struct DraftSyncGate {
    last_sent: ComposerDraft,
}

impl DraftSyncGate {
    fn should_send(&mut self, draft: &ComposerDraft) -> bool {
        if draft == &self.last_sent {
            return false;
        }
        self.last_sent = draft.clone();
        true
    }

    fn mark_consumed(&mut self) {
        self.last_sent = ComposerDraft::default();
    }
}

/// Latest-wins snapshot slot for the daemon subscription. A slow UI keeps only
/// the newest state tree instead of queueing every intermediate full snapshot.
struct SnapshotChannel {
    snapshots: tokio::sync::watch::Sender<Option<Arc<DaemonStateSnapshot>>>,
}

impl SnapshotChannel {
    fn new() -> (
        Self,
        tokio::sync::watch::Receiver<Option<Arc<DaemonStateSnapshot>>>,
    ) {
        let (snapshots, receiver) = tokio::sync::watch::channel(None);
        (Self { snapshots }, receiver)
    }

    fn publish(&self, snapshot: Box<DaemonStateSnapshot>) -> bool {
        self.snapshots.send(Some(Arc::from(snapshot))).is_ok()
    }

    fn is_closed(&self) -> bool {
        self.snapshots.receiver_count() == 0
    }
}

struct SubscriptionControl {
    stop: AtomicBool,
    wake: std::sync::mpsc::Sender<()>,
    active_stream: Mutex<Option<TcpStream>>,
}

impl SubscriptionControl {
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.wake.send(());
        if let Ok(mut slot) = self.active_stream.lock()
            && let Some(stream) = slot.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn open_subscribed_reader(
    dir: &Path,
    timeout: Duration,
) -> Result<(BufReader<TcpStream>, DaemonStateSnapshot), String> {
    let mut reader = connect_verified_daemon_blocking(dir, timeout, true)?;
    write_frame(reader.get_mut(), &DesktopMessage::Subscribe).map_err(|error| error.to_string())?;
    loop {
        match read_frame(&mut reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::State { snapshot }) => {
                reader
                    .get_mut()
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .map_err(|error| error.to_string())?;
                return Ok((reader, snapshot));
            }
            Some(_) => continue,
            None => return Err("daemon closed before initial snapshot".to_owned()),
        }
    }
}

fn read_subscription_frames(
    reader: &mut BufReader<TcpStream>,
    snapshots: &SnapshotChannel,
) -> Option<String> {
    loop {
        if snapshots.is_closed() {
            return None;
        }
        match read_frame(reader) {
            Ok(Some(ServerMessage::State { snapshot })) => {
                if !snapshots.publish(Box::new(snapshot)) {
                    return None;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => return Some("daemon closed the subscription connection".to_owned()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(error) => return Some(format!("daemon subscription read failed: {error}")),
        }
    }
}

fn run_subscription_loop(
    dir: PathBuf,
    snapshots: SnapshotChannel,
    errors: tokio::sync::mpsc::UnboundedSender<String>,
    control: Arc<SubscriptionControl>,
    wake_rx: std::sync::mpsc::Receiver<()>,
) {
    let mut backoff = ReconnectBackoff::default();
    while !control.stop.load(Ordering::Relaxed) {
        match open_subscribed_reader(&dir, Duration::from_secs(10)) {
            Ok((mut reader, initial)) => {
                if let Ok(stream) = reader.get_ref().try_clone()
                    && let Ok(mut slot) = control.active_stream.lock()
                {
                    *slot = Some(stream);
                }
                if !snapshots.publish(Box::new(initial)) {
                    break;
                }
                backoff.reset();
                let reason = read_subscription_frames(&mut reader, &snapshots);
                if let Ok(mut slot) = control.active_stream.lock() {
                    slot.take();
                }
                drop(reader);
                let Some(reason) = reason else {
                    break;
                };
                if control.stop.load(Ordering::Relaxed) || snapshots.is_closed() {
                    break;
                }
                if errors.send(reason).is_err() {
                    break;
                }
            }
            Err(error) => {
                if control.stop.load(Ordering::Relaxed) {
                    break;
                }
                if errors.send(error).is_err() {
                    break;
                }
            }
        }
        let delay = backoff.next_delay();
        match wake_rx.recv_timeout(delay) {
            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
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

fn environment_delta(last: &mut Option<EnvStamp>, stamp: EnvStamp) -> bool {
    if last.as_ref() == Some(&stamp) {
        return false;
    }
    *last = Some(stamp);
    true
}

fn read_call_result(
    reader: &mut BufReader<TcpStream>,
    id: u64,
    timeout: Duration,
) -> Result<(Result<Value, String>, Option<DaemonStateSnapshot>), String> {
    reader
        .get_mut()
        .set_read_timeout(Some(timeout))
        .map_err(|error| error.to_string())?;
    loop {
        match read_frame(reader).map_err(|error| error.to_string())? {
            Some(ServerMessage::CallResult {
                id: reply_id,
                result,
                snapshot,
            }) if reply_id == id => {
                return Ok((result, snapshot));
            }
            // Skip unrelated replies and unprompted frames (Devices, State, etc.).
            Some(_) => continue,
            None => return Err("daemon closed before reply".to_owned()),
        }
    }
}

const IPC_CALL_TIMEOUT: Duration = Duration::from_secs(60);

type IpcCallResult = Result<(Result<Value, String>, Option<DaemonStateSnapshot>), String>;

enum WorkReply {
    Async(tokio::sync::oneshot::Sender<IpcCallResult>),
    Sync(std::sync::mpsc::Sender<IpcCallResult>),
}

impl WorkReply {
    fn send(self, result: IpcCallResult) {
        match self {
            WorkReply::Async(tx) => {
                let _ = tx.send(result);
            }
            WorkReply::Sync(tx) => {
                let _ = tx.send(result);
            }
        }
    }
}

struct WorkItem {
    method: String,
    args: Value,
    reply: WorkReply,
}

struct IpcConnection {
    reader: BufReader<TcpStream>,
    env_stamp: Option<EnvStamp>,
    env_sent: bool,
}

struct IpcWorkerInner {
    tx: std::sync::mpsc::Sender<WorkItem>,
    stop: Arc<AtomicBool>,
    active_stream: Arc<Mutex<Option<TcpStream>>>,
}

impl Drop for IpcWorkerInner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut slot) = self.active_stream.lock()
            && let Some(stream) = slot.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // `tx` drops next, closing `rx` so a worker blocked on recv wakes up and exits.
        // Never block Store teardown joining a worker mid-socket-call; it exits right after.
    }
}

/// Serialized FIFO IPC worker: one background thread and one persistent
/// non-subscribed daemon socket execute RPCs one at a time in submission order.
#[derive(Clone)]
pub(crate) struct IpcWorker {
    inner: Arc<IpcWorkerInner>,
}

impl IpcWorker {
    fn new(dir: PathBuf) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<WorkItem>();
        let stop = Arc::new(AtomicBool::new(false));
        let active_stream = Arc::new(Mutex::new(None));
        let thread_stop = stop.clone();
        let thread_active = active_stream.clone();
        let spawn_result = std::thread::Builder::new()
            .name("peno-daemon-rpc".to_owned())
            .spawn(move || run_ipc_worker(dir, rx, thread_stop, thread_active));
        if let Err(error) = spawn_result {
            eprintln!("peno desktop: cannot start daemon IPC worker: {error}");
        }
        Self {
            inner: Arc::new(IpcWorkerInner {
                tx,
                stop,
                active_stream,
            }),
        }
    }

    fn submit(&self, method: &str, args: Value, reply: WorkReply) {
        let item = WorkItem {
            method: method.to_owned(),
            args,
            reply,
        };
        if let Err(error) = self.inner.tx.send(item) {
            error
                .0
                .reply
                .send(Err("daemon IPC worker is not running".to_owned()));
        }
    }

    fn call_receiver(
        &self,
        method: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<IpcCallResult> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.submit(method, args, WorkReply::Async(tx));
        rx
    }

    async fn call(&self, method: &str, args: Value) -> IpcCallResult {
        self.call_receiver(method, args)
            .await
            .unwrap_or_else(|_| Err("daemon IPC worker stopped".to_owned()))
    }

    fn call_sync(&self, method: &str, args: Value) -> IpcCallResult {
        let (tx, rx) = std::sync::mpsc::channel();
        self.submit(method, args, WorkReply::Sync(tx));
        rx.recv_timeout(IPC_CALL_TIMEOUT + Duration::from_secs(5))
            .unwrap_or_else(|_| Err("daemon IPC worker did not respond".to_owned()))
    }
}

fn close_ipc_connection(connection: &mut Option<IpcConnection>, active: &Mutex<Option<TcpStream>>) {
    if let Some(conn) = connection.take() {
        let _ = conn.reader.get_ref().shutdown(Shutdown::Both);
    }
    if let Ok(mut slot) = active.lock() {
        slot.take();
    }
}

fn run_ipc_worker(
    dir: PathBuf,
    rx: std::sync::mpsc::Receiver<WorkItem>,
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<TcpStream>>>,
) {
    let mut connection: Option<IpcConnection> = None;
    while !stop.load(Ordering::Relaxed) {
        let item = match rx.recv() {
            Ok(item) => item,
            Err(_) => break,
        };
        if stop.load(Ordering::Relaxed) {
            item.reply.send(Err("daemon IPC worker stopped".to_owned()));
            break;
        }
        let outcome = run_ipc_work_item(&dir, &mut connection, &active, &item, &stop);
        item.reply.send(outcome);
    }
    close_ipc_connection(&mut connection, &active);
}

fn run_ipc_work_item(
    dir: &Path,
    connection: &mut Option<IpcConnection>,
    active: &Mutex<Option<TcpStream>>,
    item: &WorkItem,
    stop: &AtomicBool,
) -> IpcCallResult {
    // Retry connection setup before writing the call. Once written, failures are
    // reported without resending so non-idempotent commands are never duplicated.
    for attempt in 0..2 {
        if stop.load(Ordering::Relaxed) {
            return Err("daemon IPC worker stopped".to_owned());
        }
        if connection.is_none() {
            match connect_verified_daemon_blocking(dir, IPC_CALL_TIMEOUT, false) {
                Ok(reader) => {
                    if let Ok(stream) = reader.get_ref().try_clone()
                        && let Ok(mut slot) = active.lock()
                    {
                        *slot = Some(stream);
                    }
                    *connection = Some(IpcConnection {
                        reader,
                        env_stamp: None,
                        env_sent: false,
                    });
                }
                Err(error) => {
                    close_ipc_connection(connection, active);
                    if attempt == 1 {
                        return Err(error);
                    }
                    continue;
                }
            }
        }
        let Some(conn) = connection.as_mut() else {
            return Err("daemon IPC connection unavailable".to_owned());
        };
        let vars: HashMap<String, String> = std::env::vars().collect();
        let stamp = peno_daemon::local::read_endpoint(dir).map(|endpoint| EnvStamp {
            port: endpoint.port,
            pid: endpoint.pid,
            token: endpoint.token,
            vars: vars.clone(),
        });
        let should_send_env = match stamp {
            Some(stamp) => environment_delta(&mut conn.env_stamp, stamp),
            None => !conn.env_sent,
        };
        if should_send_env
            && let Err(error) =
                write_frame(conn.reader.get_mut(), &DesktopMessage::Environment { vars })
        {
            let message = format!("failed to send daemon environment: {error}");
            close_ipc_connection(connection, active);
            if attempt == 1 {
                return Err(message);
            }
            continue;
        }
        conn.env_sent = true;

        let id = NEXT_CALL_ID.fetch_add(1, Ordering::Relaxed);
        if let Err(error) = write_frame(
            conn.reader.get_mut(),
            &DesktopMessage::Call {
                id,
                method: item.method.clone(),
                args: item.args.clone(),
            },
        ) {
            close_ipc_connection(connection, active);
            return Err(format!("failed to write daemon call `{id}`: {error}"));
        }
        match read_call_result(&mut conn.reader, id, IPC_CALL_TIMEOUT) {
            Ok(result) => return Ok(result),
            Err(error) => {
                close_ipc_connection(connection, active);
                return Err(error);
            }
        }
    }
    Err("daemon IPC connection failed".to_owned())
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
        last_attempt_at: catalog.last_attempt_at,
        last_error: catalog.last_error,
        consecutive_failures: catalog.consecutive_failures,
        next_retry_at: catalog.next_retry_at,
        probe_generation: catalog.probe_generation,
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

impl Store {
    pub fn new() -> Self {
        let daemon_dir = resolve_and_migrate_daemon_dir(
            std::env::var_os("NSH_PENO_DAEMON_DIR"),
            peno_daemon::local::state_dir(),
            data_dir(),
        );
        Self::build(daemon_dir, true)
    }

    fn build(daemon_dir: PathBuf, connect_daemon: bool) -> Self {
        let owner = Owner::current();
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
        let ipc_worker = IpcWorker::new(daemon_dir.clone());
        let theme = super::ui_prefs::load_theme();
        let language = super::ui_prefs::load_language();
        let sidebar_width = super::ui_prefs::load_sidebar_width()
            .map(clamp_sidebar_width)
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH);
        let store = Store {
            owner,
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                skill_cache: RefCell::new(super::skills::SkillCache::default()),
                skill_revision: signal(0),
                draft_sync_gates: RefCell::new(HashMap::new()),
                agents: signal(Vec::new()),
                installs: provider::ALL_PROVIDERS
                    .iter()
                    .map(|&kind| (kind, install::InstallJob::new()))
                    .collect(),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                rename_target: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                automations: signal(Vec::new()),
                automation_runs: signal(Vec::new()),
                main_pane: signal(MainPane::Chat),
                quotas: signal(Vec::new()),
                quota_refreshing: signal(false),
                quota_enabled_providers: signal(Vec::new()),
                bots: signal(Vec::new()),
                bots_open: signal(false),
                last_bot: Cell::new(None),
                last_project: Cell::new(None),
                bot_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(None),
                default_models: signal(HashMap::new()),
                default_permission_modes: signal(HashMap::new()),
                agent_launch: signal(HashMap::new()),
                agent_models: signal(HashMap::new()),
                theme: signal(theme),
                language: signal(language),
                voice_control: stored(None),
                voice_language: signal(super::voice_prefs::load()),
                auto_title_summary: signal(false),
                follow_up_behavior: signal(FollowUpBehavior::Queue),
                prevent_sleep: signal(false),
                lan_access: signal(false),
                http_proxy: signal(String::new()),
                http_proxy_bypass: signal(String::new()),
                sidebar_width: signal(sidebar_width),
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
                workspace_open_queue: std::sync::Arc::new(tokio::sync::Mutex::new(())),
                composer_focus_request: signal(None),
                daemon_error: signal(None),
                ipc_worker,
                in_flight_sends: RefCell::new(std::collections::HashSet::new()),
                rpc_seq_next: std::cell::Cell::new(0),
                rpc_seq_applied: std::cell::Cell::new(0),
                subscription_applies: std::cell::Cell::new(0),
            }),
        };
        apply_language(language);
        if theme != ThemePreference::System {
            set_color_scheme(theme.appearance());
        }
        if connect_daemon {
            store.start_subscription();
            if update_supported {
                store.check_updates(true);
            }
        }
        set_interval(Duration::from_secs(1), move || clock.set(Instant::now()));
        store
    }

    fn start_subscription(&self) {
        let dir = self.daemon_dir();
        let (wake_tx, wake_rx) = std::sync::mpsc::channel();
        let control = Arc::new(SubscriptionControl {
            stop: AtomicBool::new(false),
            wake: wake_tx,
            active_stream: Mutex::new(None),
        });
        let (snapshots, mut snap_rx) = SnapshotChannel::new();
        let (error_tx, mut error_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let thread_control = control.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("peno-daemon-client".to_owned())
            .spawn(move || run_subscription_loop(dir, snapshots, error_tx, thread_control, wake_rx))
        {
            let err_sig = self.daemon_error_signal();
            set_if_changed(
                err_sig,
                Some(format!("cannot start daemon client thread: {error}")),
            );
            return;
        }
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                loop {
                    tokio::select! {
                        changed = snap_rx.changed() => {
                            if changed.is_err() { break; }
                            let snapshot = snap_rx.borrow_and_update().clone();
                            if let Some(snapshot) = snapshot {
                                store.inner.with(|inner| {
                                    inner
                                        .subscription_applies
                                        .set(inner.subscription_applies.get() + 1)
                                });
                                store.apply_daemon_snapshot(
                                    Arc::try_unwrap(snapshot).unwrap_or_else(|arc| (*arc).clone()),
                                );
                                store.set_daemon_error(None);
                            }
                        }
                        error = error_rx.recv() => {
                            let Some(message) = error else { break; };
                            store.set_daemon_error(Some(message));
                        }
                    }
                }
            }));
            let cleanup_control = control.clone();
            cleanup(move || cleanup_control.stop());
        });
    }

    fn set_daemon_error(&self, error: Option<String>) {
        let signal = self.daemon_error_signal();
        if signal.with_untracked(|current| current.as_ref() == error.as_ref()) {
            return;
        }
        signal.set(error);
    }

    fn ipc_worker(&self) -> IpcWorker {
        self.inner.with(|inner| inner.ipc_worker.clone())
    }

    fn next_rpc_snapshot_guard(&self, skip_if_subscription_advanced: bool) -> RpcSnapshotGuard {
        self.inner.with(|inner| {
            let seq = inner.rpc_seq_next.get().wrapping_add(1);
            inner.rpc_seq_next.set(seq);
            RpcSnapshotGuard {
                seq,
                subscription_applies: inner.subscription_applies.get(),
                skip_if_subscription_advanced,
            }
        })
    }

    fn apply_rpc_snapshot(&self, snapshot: DaemonStateSnapshot, guard: RpcSnapshotGuard) {
        let should_apply = self.inner.with(|inner| {
            let can_apply = guard.seq > inner.rpc_seq_applied.get()
                && !(guard.skip_if_subscription_advanced
                    && inner.subscription_applies.get() != guard.subscription_applies);
            if guard.seq > inner.rpc_seq_applied.get() {
                inner.rpc_seq_applied.set(guard.seq);
            }
            can_apply
        });
        if should_apply {
            self.apply_daemon_snapshot(snapshot);
        }
    }

    fn apply_rpc_reply(&self, snapshot: Option<DaemonStateSnapshot>, guard: RpcSnapshotGuard) {
        match snapshot {
            Some(snapshot) => self.apply_rpc_snapshot(snapshot, guard),
            None => self.inner.with(|inner| {
                if guard.seq > inner.rpc_seq_applied.get() {
                    inner.rpc_seq_applied.set(guard.seq);
                }
            }),
        }
    }

    pub(crate) async fn call_method(&self, method: &str, args: Value) -> Result<Value, String> {
        let guard = self.next_rpc_snapshot_guard(false);
        match self.ipc_worker().call(method, args).await {
            Ok((result, snapshot)) => {
                self.apply_rpc_reply(snapshot, guard);
                self.set_daemon_error(None);
                result
            }
            Err(error) => {
                self.set_daemon_error(Some(error.clone()));
                Err(error)
            }
        }
    }

    fn call_method_sync(&self, method: &str, args: Value) -> Result<Value, String> {
        // A synchronous reply can be applied before a previously submitted
        // async command (such as an install rescan) resumes on the UI thread.
        let guard = self.next_rpc_snapshot_guard(false);
        let (result, snapshot) = self.ipc_worker().call_sync(method, args)?;
        self.apply_rpc_reply(snapshot, guard);
        self.set_daemon_error(None);
        result
    }

    fn call_or_log(&self, method: &str, args: Value) {
        if let Err(error) = self.call_method_sync(method, args) {
            eprintln!("peno-daemon call {method} failed: {error}");
            self.set_daemon_error(Some(error));
        }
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
                history_loading,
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
                        && meta.draft
                        && meta.title_source == TitleSource::Default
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
                set_if_changed(existing.history_loading, history_loading);
                existing
            } else {
                self.owner.run(|| SessionModel {
                    id,
                    history_loading: signal(history_loading),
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
            // Restore the directory only on startup. Reconnects and subsequent
            // snapshots must not take over the user's local navigation.
            if self.revision_signal().get_untracked() == 0
                && let Some(bot) = untracked(|| self.daemon_workspace()).and_then(|ws| ws.bot_owner)
            {
                self.inner.with(|inner| inner.last_bot.set(Some(bot)));
                self.inner.with(|inner| inner.bots_open).set(true);
            }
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
            self.inner.with(|inner| inner.default_permission_modes),
            snapshot.default_permission_modes.into_iter().collect(),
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
        set_if_changed(self.quota_refreshing_signal(), snapshot.quota_refreshing);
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

    fn daemon_workspace(&self) -> Option<WorkspaceModel> {
        let index = self.active_workspace_index()?;
        self.workspaces_signal()
            .with(|list| list.get(index).copied())
    }

    pub fn active_workspace(&self) -> Option<WorkspaceModel> {
        // An empty directory must not expose the other directory's composer or commands.
        let bots = self.bots_open();
        self.daemon_workspace()
            .filter(|ws| ws.bot_owner.is_some() == bots)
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
        // Present on the initiating window, but keep the answer alive if the
        // menu or sidebar that launched the picker is rebuilt while it is open.
        let selection = file_dialog()
            .title(tr("Choose Project Folder", "选择项目文件夹"))
            .open_folder();
        self.owner.run(move || {
            spawn(async move {
                match selection.await {
                    Ok(Some(path)) => store.add_workspace(path),
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("peno desktop: folder picker failed: {error}");
                        store.show_workspace_drop_notice(tr(
                            "Could not open the folder picker. Try dragging a folder into the window.",
                            "无法打开文件夹选择器，请尝试将文件夹拖入窗口。",
                        ));
                    }
                }
            });
        });
    }

    pub(crate) fn folder_drop_preview_signal(&self) -> Signal<Option<FolderDropPreview>> {
        self.inner.with(|inner| inner.folder_drop_preview)
    }

    pub(crate) fn folder_drop_blocked(&self) -> bool {
        self.image_preview_signal().get_untracked().is_some()
            || self.rename_target().get_untracked().is_some()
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

    /// Folder picks and drops share one ordered queue and the same feedback.
    pub fn add_workspace(&self, path: PathBuf) {
        let store = *self;
        let queue = self.inner.with(|inner| inner.workspace_open_queue.clone());
        self.owner.run(move || {
            spawn(async move {
                let _guard = queue.lock().await;
                // The subscription may deliver the new workspace before the call returns.
                let previous = store.workspaces_signal().get_untracked();
                let result = store
                    .call_method("add_workspace", json!({ "path": path.to_string_lossy() }))
                    .await;
                batch(|| {
                    match result {
                        Ok(Value::Bool(true)) => {
                            store.show_directory(false);
                            if store.active_workspace().is_some_and(|ws| previous.contains(&ws)) {
                                store.show_workspace_drop_notice(tr(
                                    "Workspace already open. Switched to it.",
                                    "工作区已打开，已切换到该工作区。",
                                ));
                            } else {
                                store.dismiss_workspace_drop_notice();
                            }
                        }
                        Ok(_) => store.show_workspace_drop_notice(tr(
                            "Could not open folder.",
                            "无法打开文件夹。",
                        )),
                        Err(error) => {
                            eprintln!("peno-daemon call add_workspace failed: {error}");
                            store.show_workspace_drop_notice(tr(
                                "Could not open folder. Check that the Peno service is running and try again.",
                                "无法打开文件夹。请确认 Peno 后台服务正在运行后重试。",
                            ));
                        }
                    }
                });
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

    pub async fn set_workspace_icon_from_file(
        &self,
        id: WorkspaceId,
        source: &Path,
    ) -> Result<(), String> {
        self.call_method(
            "set_workspace_icon_from_file",
            json!({ "workspace": id, "path": source.to_string_lossy() }),
        )
        .await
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
        .await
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
        self.agent_skills_impl(workspace, kind, true)
    }

    pub fn agent_skills_snapshot(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
    ) -> Vec<super::skills::AgentSkill> {
        self.agent_skills_impl(workspace, kind, false)
    }

    fn agent_skills_impl(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
        subscribe: bool,
    ) -> Vec<super::skills::AgentSkill> {
        if subscribe {
            let _ = self.inner.with(|inner| inner.skill_revision).get();
        }
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let (cached, fresh) = self.inner.with(|inner| {
            let cache = inner.skill_cache.borrow();
            (
                cache.cached(&path, kind),
                cache.fresh(&path, kind, Duration::from_secs(5)).is_some(),
            )
        });
        if !fresh {
            self.spawn_agent_skills_fetch(workspace.id, path, kind);
        }
        cached.unwrap_or_default()
    }

    fn spawn_agent_skills_fetch(
        &self,
        workspace_id: WorkspaceId,
        path: PathBuf,
        kind: ProviderKind,
    ) {
        let started = self
            .inner
            .with(|inner| inner.skill_cache.borrow_mut().begin_fetch(&path, kind));
        if !started {
            return;
        }
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                let result = store
                    .call_method(
                        "agent_skills",
                        json!({ "workspace": workspace_id, "provider": kind }),
                    )
                    .await
                    .and_then(super::skills::parse_agent_skills_value);
                match result {
                    Ok(skills) => {
                        let revision = store.inner.with(|inner| {
                            inner
                                .skill_cache
                                .borrow_mut()
                                .finish_fetch(&path, kind, skills);
                            inner.skill_revision
                        });
                        revision.update(|value| *value = value.wrapping_add(1));
                    }
                    Err(error) => {
                        eprintln!("peno-daemon call agent_skills failed: {error}");
                        store.inner.with(|inner| {
                            inner.skill_cache.borrow_mut().fail_fetch(&path, kind);
                        });
                    }
                }
            }));
        });
    }

    fn show_directory(&self, bots: bool) {
        // The directory binding reads the store synchronously when these signals change.
        batch(|| {
            self.inner.with(|inner| inner.bots_open).set(bots);
            self.main_pane_signal().set(MainPane::Chat);
        });
    }

    pub(crate) fn bots_open(&self) -> bool {
        self.inner.with(|inner| inner.bots_open.get())
    }

    pub(crate) fn open_sessions(&self) {
        self.show_directory(false);
        if self
            .daemon_workspace()
            .is_some_and(|ws| ws.bot_owner.is_some())
        {
            let last = self.inner.with(|inner| inner.last_project.get());
            let project = self.workspaces_signal().with_untracked(|list| {
                list.iter()
                    .filter(|ws| ws.bot_owner.is_none())
                    .max_by_key(|ws| Some(ws.id) == last)
                    .copied()
            });
            if let Some(ws) = project {
                if let Some(id) = ws.active.get_untracked() {
                    self.select_in_workspace(ws, id);
                } else {
                    self.new_session_in_workspace(ws);
                }
            }
        }
    }

    pub(crate) fn open_bots(&self) {
        self.show_directory(true);
        if let Some(ws) = self.daemon_workspace() {
            if ws.bot_owner.is_some() {
                return;
            }
            self.inner.with(|inner| inner.last_project.set(Some(ws.id)));
        }
        let last = self.inner.with(|inner| inner.last_bot.get());
        if let Some(id) = last.filter(|&id| self.bot(id).is_some()) {
            let store = *self;
            self.owner.run(move || {
                spawn(async move {
                    store.open_bot(id).await;
                });
            });
        }
    }

    pub fn new_session(&self) {
        self.show_directory(false);
        self.call_or_log("new_session", json!({}));
    }

    pub fn new_session_in_workspace(&self, workspace: WorkspaceModel) {
        self.show_directory(false);
        self.call_or_log(
            "new_session_in_workspace",
            json!({ "workspace": workspace.id }),
        );
    }

    pub fn select_in_workspace(&self, workspace: WorkspaceModel, session_id: SessionId) {
        self.show_directory(workspace.bot_owner.is_some());
        self.call_or_log(
            "select_in_workspace",
            json!({ "workspace": workspace.id, "session": session_id }),
        );
    }

    pub fn focus_session(&self, session_id: SessionId) {
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                if let Ok(Value::Bool(true)) = store
                    .call_method("focus_session", json!({ "session": session_id }))
                    .await
                {
                    store.show_directory(
                        store
                            .daemon_workspace()
                            .is_some_and(|ws| ws.bot_owner.is_some()),
                    );
                }
            }));
        });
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
        if let Some(session) = self.active_session() {
            self.confirm_delete_session_in(workspace, session);
        }
    }

    pub(crate) fn confirm_delete_session_in(
        &self,
        workspace: WorkspaceModel,
        session: SessionModel,
    ) {
        let session_id = session.id;
        let title = session.meta.with_untracked(|meta| meta.title.clone());
        let store = *self;
        self.owner.run(move || {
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
            })
        });
    }

    pub fn rename_session(&self, workspace: WorkspaceModel, id: SessionId, title: String) {
        self.call_or_log(
            "rename_session",
            json!({ "workspace": workspace.id, "session": id, "title": title }),
        );
    }

    pub async fn regenerate_session_title(&self, workspace: WorkspaceModel, id: SessionId) -> bool {
        self.call_method(
            "regenerate_session_title",
            json!({ "workspace": workspace.id, "session": id }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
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
        let draft = model.draft.get_untracked();
        if model
            .meta
            .with_untracked(|meta| meta.draft && meta.title_source == TitleSource::Default)
        {
            let preview = draft_preview_title(&draft);
            if model.meta.with_untracked(|meta| meta.title != preview) {
                model.meta.update(|meta| meta.title = preview);
            }
        }
        let due = self.inner.with(|inner| {
            inner
                .draft_sync_gates
                .borrow_mut()
                .entry(session_id)
                .or_default()
                .should_send(&draft)
        });
        if due {
            self.call_or_log(
                "set_draft",
                json!({ "session": session_id, "draft": draft }),
            );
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

    pub async fn send_composer(&self) -> SendOutcome {
        self.send_composer_with(None).await
    }

    pub async fn send_composer_with(&self, mode: Option<SendMode>) -> SendOutcome {
        let Some(session) = self.active_session() else {
            self.new_session();
            return SendOutcome::Handled;
        };
        self.send_draft_for_session(session, mode).await
    }

    async fn send_draft_for_session(
        &self,
        session: SessionModel,
        mode: Option<SendMode>,
    ) -> SendOutcome {
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return SendOutcome::Rejected {
                reason: "empty".into(),
            };
        }
        let pre_status = session.meta.get_untracked().status;
        let optimistic_running = pre_status == SessionStatus::Idle;
        self.inner.with(|inner| {
            inner
                .draft_sync_gates
                .borrow_mut()
                .entry(session.id)
                .or_default()
                .mark_consumed();
            inner.in_flight_sends.borrow_mut().insert(session.id);
        });
        // Optimistically clear before awaiting the RPC so a fast follow-up prompt
        // starts from an empty composer instead of appending to the sent text.
        // Daemon snapshots never write local `session.draft`, so they cannot
        // resurrect the cleared draft while the send is in flight.
        session.draft.update(ComposerDraft::clear);
        if optimistic_running {
            session
                .meta
                .update(|meta| meta.status = SessionStatus::Running);
        }

        let mut args = json!({ "draft": draft });
        if let Some(mode) = mode {
            args["mode"] = json!(mode.as_str());
        }
        // `send_composer`'s result snapshot is captured at submit time (status Running);
        // if subscription advanced during flight its newer snapshot is authoritative.
        let rpc_guard = self.next_rpc_snapshot_guard(true);
        let response = self.ipc_worker().call("send_composer", args).await;
        // Clear in-flight before applying the send's own authoritative snapshot.
        self.inner.with(|inner| {
            inner.in_flight_sends.borrow_mut().remove(&session.id);
        });
        let outcome = match response {
            Ok((result, snapshot)) => {
                self.apply_rpc_reply(snapshot, rpc_guard);
                self.set_daemon_error(None);
                result
                    .ok()
                    .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
                    .unwrap_or(SendOutcome::Rejected {
                        reason: "not_sent".into(),
                    })
            }
            Err(error) => {
                self.set_daemon_error(Some(error));
                SendOutcome::Rejected {
                    reason: "not_sent".into(),
                }
            }
        };
        if !outcome.consumed() {
            if session.draft.with_untracked(ComposerDraft::is_empty) {
                // Restore on failure only when the user has not typed new text meanwhile.
                session.draft.set(draft);
            }
            if optimistic_running {
                session.meta.update(|meta| {
                    if meta.status == SessionStatus::Running {
                        meta.status = pre_status;
                    }
                });
            }
        }
        outcome
    }

    pub async fn withdraw_queued(&self, session_id: SessionId, id: u64) -> Option<ComposerDraft> {
        let value = self
            .call_method(
                "withdraw_queued",
                json!({ "session": session_id, "id": id }),
            )
            .await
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

    pub fn remove_queued(&self, session_id: SessionId, id: u64) {
        self.call_or_log("remove_queued", json!({ "session": session_id, "id": id }));
    }

    pub async fn promote_queued(&self, session_id: SessionId, id: u64) -> SendOutcome {
        self.call_method("promote_queued", json!({ "session": session_id, "id": id }))
            .await
            .ok()
            .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
            .unwrap_or(SendOutcome::Rejected {
                reason: "not_sent".into(),
            })
    }

    pub fn resume_queue(&self, session_id: SessionId) {
        self.call_or_log("resume_queue", json!({ "session": session_id }));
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

    pub async fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_method(
            "send_message",
            json!({ "session": session_id, "text": text }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }

    pub async fn queue_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_method(
            "queue_message",
            json!({ "session": session_id, "text": text }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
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
        let confirm = peno_chat_presentation::full_access_confirmation(crate::i18n::chinese());
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(confirm.title.to_owned()),
                    message: Some(confirm.message.to_owned()),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: confirm.confirm.to_owned(),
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

    pub fn refresh_agent_models(&self, kind: ProviderKind) {
        self.call_or_log(
            "refresh_agent_models",
            json!({ "provider": kind, "force": true }),
        );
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
            inner.skill_cache.borrow_mut().clear();
        });
        if let Some(workspace) = self.active_workspace() {
            self.refresh_git_checkout(workspace);
        }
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

    pub fn default_permission_modes_signal(&self) -> Signal<HashMap<ProviderKind, PermissionMode>> {
        self.inner.with(|inner| inner.default_permission_modes)
    }

    /// Default permission mode for new sessions of `kind`, falling back to
    /// the provider's own default when no supported preference is saved.
    pub fn default_permission_mode_for(&self, kind: ProviderKind) -> PermissionMode {
        let supported = provider::provider(kind).permission_modes();
        if let Some(mode) = self
            .default_permission_modes_signal()
            .get()
            .get(&kind)
            .copied()
            .filter(|mode| supported.contains(mode))
        {
            return mode;
        }
        let default = provider::provider(kind).default_permission_mode();
        if supported.contains(&default) {
            default
        } else {
            PermissionMode::Ask
        }
    }

    pub fn set_default_permission_mode(&self, kind: ProviderKind, mode: PermissionMode) {
        self.call_or_log(
            "set_default_permission_mode",
            json!({ "provider": kind, "mode": mode.as_str() }),
        );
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
        let configured = self.default_model_for(kind);
        let catalog = self.agent_model_catalog(kind);
        let model = configured.map(|configured| {
            catalog
                .models
                .iter()
                .find(|option| configured.same_model(option))
                .cloned()
                .unwrap_or(configured)
        });
        self.agent_model_effort_options(kind, model.as_ref())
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
        super::ui_prefs::save_sidebar_width(width);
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
            let vc = owner.run(crate::ui::composer::voice::VoiceControl::new);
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
        self.language_signal().set(language);
        apply_language(language);
        super::ui_prefs::save_language(language);
        self.call_or_log("set_language", json!({ "language": language.as_str() }));
    }

    pub fn set_theme(&self, theme: ThemePreference) {
        self.theme_signal().set(theme);
        set_color_scheme(theme.appearance());
        super::ui_prefs::save_theme(theme);
        self.call_or_log("set_theme", json!({ "theme": theme.as_str() }));
    }

    pub fn refresh_agents(&self) {
        self.inner
            .with(|inner| inner.skill_cache.borrow_mut().clear());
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

    pub(crate) fn has_agent_command(&self, status: &AgentStatus) -> bool {
        status.installed
            || self.agent_launch_signal().with(|configs| {
                configs
                    .get(&status.kind)
                    .is_some_and(LaunchConfig::has_command)
            })
    }

    pub fn is_status_selectable(&self, status: &AgentStatus) -> bool {
        status.enabled && self.has_agent_command(status)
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

    pub(crate) fn rename_target(&self) -> Signal<Option<RenameTarget>> {
        self.inner.with(|inner| inner.rename_target)
    }

    pub fn request_rename_active_session(&self) {
        if let (Some(workspace), Some(session)) = (self.active_workspace(), self.active_session()) {
            self.rename_target()
                .set(Some(RenameTarget::Session(workspace.id, session.id)));
        }
    }

    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.sidebar_search_focus_request)
    }

    pub fn request_sidebar_search_focus(&self) {
        if self.main_pane_signal().get_untracked() == MainPane::Remote {
            self.open_sessions();
        }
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

    pub(crate) fn main_pane_signal(&self) -> Signal<MainPane> {
        self.inner.with(|inner| inner.main_pane)
    }

    pub fn quotas_signal(&self) -> Signal<Vec<ProviderQuota>> {
        self.inner.with(|inner| inner.quotas)
    }

    pub fn quota_refreshing_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.quota_refreshing)
    }

    pub fn quota_enabled_providers_signal(&self) -> Signal<Vec<ProviderKind>> {
        self.inner.with(|inner| inner.quota_enabled_providers)
    }

    pub fn open_usage(&self) {
        self.main_pane_signal().set(MainPane::Usage);
    }

    pub fn toggle_usage(&self) {
        self.main_pane_signal().update(|pane| {
            *pane = if *pane == MainPane::Usage {
                MainPane::Chat
            } else {
                MainPane::Usage
            };
        });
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
        self.main_pane_signal().set(MainPane::Schedule);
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

    pub async fn create_automation(&self, input: AutomationInput) -> Result<u64, String> {
        let result = self
            .call_method("create_automation", json!({ "input": input }))
            .await?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub async fn update_automation(&self, id: u64, input: AutomationInput) -> Result<(), String> {
        self.call_method("update_automation", json!({ "id": id, "input": input }))
            .await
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

    pub async fn run_automation_now(&self, id: u64) -> Result<u64, String> {
        let result = self
            .call_method("run_automation_now", json!({ "id": id }))
            .await?;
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
        self.call_method_sync("suggested_bot_avatar", json!({}))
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
        self.call_method_sync("bot_docs", json!({ "id": id }))
            .ok()
            .and_then(|value| serde_json::from_value::<(String, String)>(value).ok())
            .unwrap_or_default()
    }

    pub async fn save_bot(&self, id: Option<BotId>, input: &BotInput) -> Result<BotId, String> {
        let result = self
            .call_method("save_bot", json!({ "id": id, "input": input }))
            .await?;
        serde_json::from_value(result).map_err(|error| error.to_string())
    }

    pub fn delete_bot(&self, id: BotId) {
        self.call_or_log("delete_bot", json!({ "id": id }));
        if self.bot(id).is_none() {
            self.close_bot_settings();
        }
    }

    pub async fn open_bot(&self, bot_id: BotId) -> bool {
        let opened = matches!(
            self.call_method("open_bot", json!({ "id": bot_id })).await,
            Ok(Value::Bool(true))
        );
        if opened {
            self.inner.with(|inner| inner.last_bot.set(Some(bot_id)));
            self.show_directory(true);
        }
        opened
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
            default_permission_modes: Vec::new(),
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
            quota_refreshing: false,
            quota_enabled_providers: Vec::new(),
            persist_error: None,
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
            let first = read_client_line(&mut reader);
            let call = if matches!(first, DesktopMessage::Environment { .. }) {
                read_client_line(&mut reader)
            } else {
                first
            };
            let DesktopMessage::Call { id, method, .. } = call else {
                panic!("expected Call frame");
            };
            assert_eq!(method, "add_workspace");
            std::thread::sleep(Duration::from_millis(600));
            write_frame(
                &mut stream,
                &ServerMessage::CallResult {
                    id,
                    result: Ok(json!(true)),
                    snapshot: Some(empty_snapshot()),
                },
            )
            .unwrap();
        });

        let worker = IpcWorker::new(dir.clone());
        let call_worker = worker.clone();
        let mut future = std::pin::pin!(async move {
            call_worker
                .call("add_workspace", json!({ "path": "/tmp/example" }))
                .await
        });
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

    fn temp_test_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("peno-client-{tag}-{}-{nanos}", std::process::id()))
    }

    fn write_endpoint_for_listener(dir: &Path, listener: &std::net::TcpListener, token: &str) {
        std::fs::create_dir_all(dir).unwrap();
        peno_daemon::local::write_endpoint(
            dir,
            &peno_daemon::local::Endpoint {
                port: listener.local_addr().unwrap().port(),
                token: token.to_owned(),
                pid: std::process::id(),
            },
        )
        .unwrap();
    }

    fn accept_subscribed_client(
        listener: &std::net::TcpListener,
        token: &str,
        snapshot: StateSnapshot,
    ) -> BufReader<TcpStream> {
        let (mut stream, _) = listener.accept().expect("accept subscriber");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        assert!(matches!(
            read_client_line(&mut reader),
            DesktopMessage::Hello { token: got } if got == token
        ));
        write_frame(
            &mut stream,
            &ServerMessage::Welcome {
                saved_address: None,
                build: Some(peno_daemon::local::BUILD_ID.to_owned()),
            },
        )
        .unwrap();
        assert!(matches!(
            read_client_line(&mut reader),
            DesktopMessage::Subscribe
        ));
        write_frame(&mut stream, &ServerMessage::State { snapshot }).unwrap();
        reader
    }

    #[test]
    fn call_method_uses_unique_ids_skips_unrelated_replies_and_dedups_environment() {
        let dir = temp_test_dir("rpc-ids");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        write_endpoint_for_listener(&dir, &listener, "rpc-id-token");
        let server = std::thread::spawn(move || {
            let mut ids = Vec::new();
            let mut env_frames = 0_u32;
            let (mut stream, _) = listener.accept().expect("accept rpc client");
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            assert!(matches!(
                read_client_line(&mut reader),
                DesktopMessage::Hello { .. }
            ));
            write_frame(
                &mut stream,
                &ServerMessage::Welcome {
                    saved_address: None,
                    build: Some(peno_daemon::local::BUILD_ID.to_owned()),
                },
            )
            .unwrap();
            for index in 0..2_u64 {
                let call = loop {
                    match read_client_line(&mut reader) {
                        DesktopMessage::Environment { .. } => env_frames += 1,
                        call @ DesktopMessage::Call { .. } => break call,
                        other => panic!("unexpected frame before Call: {other:?}"),
                    }
                };
                let DesktopMessage::Call { id, method, .. } = call else {
                    unreachable!()
                };
                assert_eq!(method, "ping");
                ids.push(id);
                write_frame(
                    &mut stream,
                    &ServerMessage::CallResult {
                        id: id.wrapping_add(10_000),
                        result: Ok(json!("unrelated")),
                        snapshot: Some(empty_snapshot()),
                    },
                )
                .unwrap();
                write_frame(
                    &mut stream,
                    &ServerMessage::CallResult {
                        id,
                        result: Ok(json!(index)),
                        snapshot: Some(empty_snapshot()),
                    },
                )
                .unwrap();
            }
            (ids, env_frames)
        });
        let worker = IpcWorker::new(dir.clone());
        let (first, _) = worker
            .call_sync("ping", json!({}))
            .expect("first call transport succeeds");
        let (second, _) = worker
            .call_sync("ping", json!({}))
            .expect("second call transport succeeds");
        drop(worker);
        let (ids, env_frames) = server.join().expect("server thread");
        assert_eq!(first, Ok(json!(0)), "must ignore CallResult for another id");
        assert_eq!(
            second,
            Ok(json!(1)),
            "must ignore CallResult for another id"
        );
        assert_ne!(ids[0], ids[1], "each RPC call must use a fresh request id");
        assert_eq!(
            env_frames, 1,
            "Environment is sent once per persistent socket, not per call"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    static RECONNECT_TEST_INPUT: Mutex<Option<(PathBuf, std::sync::mpsc::Sender<String>)>> =
        Mutex::new(None);

    #[component]
    fn ReconnectProbeRoot() -> impl IntoElement {
        let Some((dir, tx)) = RECONNECT_TEST_INPUT.lock().unwrap().take() else {
            return view();
        };
        let store = Store::build(dir, true);
        spawn(async move {
            let mut phase = 0_u8;
            for _ in 0..320 {
                timer(Duration::from_millis(25)).await;
                let proxy = store.http_proxy_signal().get();
                let has_error = store.daemon_error_signal().get().is_some();
                if phase == 0 && proxy == "first-proxy" {
                    phase = 1;
                    let _ = tx.send("initial".to_owned());
                } else if phase == 1 && has_error {
                    phase = 2;
                    let _ = tx.send("error".to_owned());
                } else if phase == 2 && proxy == "second-proxy" && !has_error {
                    let _ = tx.send("recovered".to_owned());
                    break;
                }
            }
        });
        view()
    }

    #[test]
    fn subscription_reconnects_after_disconnect_and_reports_daemon_error() {
        let dir = temp_test_dir("reconnect");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        write_endpoint_for_listener(&dir, &listener, "reconnect-token");
        let server = std::thread::spawn(move || {
            let first = StateSnapshot {
                http_proxy: "first-proxy".to_owned(),
                ..empty_snapshot()
            };
            let reader1 = accept_subscribed_client(&listener, "reconnect-token", first);
            drop(reader1);

            let second = StateSnapshot {
                http_proxy: "second-proxy".to_owned(),
                ..empty_snapshot()
            };
            let mut reader2 = accept_subscribed_client(&listener, "reconnect-token", second);
            let mut line = String::new();
            let _ = std::io::BufRead::read_line(&mut reader2, &mut line);
        });

        let (tx, rx) = std::sync::mpsc::channel();
        *RECONNECT_TEST_INPUT.lock().unwrap() = Some((dir.clone(), tx));
        let mut config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ReconnectProbeRoot>());
        config.data_dir = Some(dir.clone());
        let app = nsh_testing::Headless::start(config).expect("start headless probe");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(6)).as_deref(),
            Ok("initial"),
            "initial snapshot should arrive"
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(6)).as_deref(),
            Ok("error"),
            "subscription disconnect should set daemon_error"
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).as_deref(),
            Ok("recovered"),
            "client should reconnect, resume snapshots and clear daemon_error"
        );
        drop(app);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    type PrefsProbeValue = (ThemePreference, f32, LanguagePreference);
    static PREFS_TEST_INPUT: Mutex<Option<(PathBuf, std::sync::mpsc::Sender<PrefsProbeValue>)>> =
        Mutex::new(None);

    #[component]
    fn PrefsProbeRoot() -> impl IntoElement {
        let Some((dir, tx)) = PREFS_TEST_INPUT.lock().unwrap().take() else {
            return view();
        };
        let store = Store::build(dir, false);
        store.theme_signal().set(ThemePreference::Dark);
        store.sidebar_width_signal().set(333.0);
        store.language_signal().set(LanguagePreference::Chinese);
        let snapshot = StateSnapshot {
            theme: "light".to_owned(),
            sidebar_width: 410.0,
            language: "en".to_owned(),
            ..empty_snapshot()
        };
        store.apply_daemon_snapshot(snapshot);
        let _ = tx.send((
            store.theme_signal().get_untracked(),
            store.sidebar_width_signal().get_untracked(),
            store.language_signal().get_untracked(),
        ));
        view()
    }

    #[test]
    fn daemon_snapshot_does_not_overwrite_local_ui_preferences() {
        let dir = temp_test_dir("local-prefs");
        let (tx, rx) = std::sync::mpsc::channel();
        *PREFS_TEST_INPUT.lock().unwrap() = Some((dir.clone(), tx));
        let mut config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<PrefsProbeRoot>());
        config.data_dir = Some(dir.clone());
        let app = nsh_testing::Headless::start(config).expect("start headless prefs probe");
        let got = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("prefs probe result");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            got,
            (ThemePreference::Dark, 333.0, LanguagePreference::Chinese)
        );
    }

    #[test]
    fn environment_delta_sends_once_and_skips_unchanged_vars() {
        let vars_a: HashMap<String, String> =
            [("A".to_owned(), "1".to_owned())].into_iter().collect();
        let stamp_a = EnvStamp {
            port: 1234,
            pid: 99,
            token: "tok".into(),
            vars: vars_a,
        };
        let mut last = None;
        assert!(environment_delta(&mut last, stamp_a.clone()));
        assert!(
            !environment_delta(&mut last, stamp_a.clone()),
            "unchanged env for the same daemon launch is not resent"
        );
        let mut changed_vars = stamp_a.vars.clone();
        changed_vars.insert("B".into(), "2".into());
        assert!(environment_delta(
            &mut last,
            EnvStamp {
                vars: changed_vars,
                ..stamp_a.clone()
            }
        ));
        assert!(environment_delta(
            &mut last,
            EnvStamp {
                port: 4321,
                ..stamp_a
            }
        ));
    }

    #[test]
    fn daemon_dir_uses_canonical_default_and_migrates_legacy_files_once() {
        let root = temp_test_dir("dir-migration");
        let legacy = root.join("legacy-app");
        let canonical = root.join("canonical-daemon");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("state.json"), "{\"marker\":\"legacy\"}").unwrap();
        std::fs::write(legacy.join("automations.json"), "[{\"id\":1}]").unwrap();
        std::fs::write(legacy.join("mobile-settings.json"), "{\"theme\":\"dark\"}").unwrap();

        let resolved =
            resolve_and_migrate_daemon_dir(None, canonical.clone(), Some(legacy.clone()));
        assert_eq!(resolved, canonical);
        assert_eq!(
            std::fs::read_to_string(canonical.join("state.json")).unwrap(),
            "{\"marker\":\"legacy\"}"
        );
        assert_eq!(
            std::fs::read_to_string(canonical.join("automations.json")).unwrap(),
            "[{\"id\":1}]"
        );
        assert_eq!(
            std::fs::read_to_string(canonical.join("mobile-settings.json")).unwrap(),
            "{\"theme\":\"dark\"}"
        );
        assert!(
            legacy.join("state.json").is_file(),
            "legacy state must remain"
        );

        std::fs::write(canonical.join("state.json"), "canonical-newer").unwrap();
        std::fs::write(legacy.join("state.json"), "legacy-changed").unwrap();
        resolve_and_migrate_daemon_dir(None, canonical.clone(), Some(legacy.clone()));
        assert_eq!(
            std::fs::read_to_string(canonical.join("state.json")).unwrap(),
            "canonical-newer",
            "migration must never overwrite canonical state.json"
        );

        let explicit = root.join("explicit-daemon");
        let resolved_explicit = resolve_and_migrate_daemon_dir(
            Some(std::ffi::OsString::from(explicit.as_os_str())),
            canonical.clone(),
            Some(legacy.clone()),
        );
        assert_eq!(resolved_explicit, explicit);
        assert!(
            !explicit.exists(),
            "explicit NSH_PENO_DAEMON_DIR must not trigger legacy migration"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reconnect_backoff_is_bounded_exponential_and_resets_after_success() {
        let mut backoff = ReconnectBackoff::default();
        let delays: Vec<Duration> = (0..8).map(|_| backoff.next_delay()).collect();
        assert_eq!(
            delays,
            vec![
                Duration::from_millis(200),
                Duration::from_millis(400),
                Duration::from_millis(800),
                Duration::from_millis(1600),
                Duration::from_millis(3200),
                Duration::from_millis(4000),
                Duration::from_millis(4000),
                Duration::from_millis(4000),
            ]
        );
        backoff.reset();
        assert_eq!(backoff.next_delay(), Duration::from_millis(200));
    }

    #[test]
    fn draft_sync_gate_coalesces_keystrokes_and_dedups_unchanged_drafts() {
        let mut gate = DraftSyncGate::default();
        assert!(!gate.should_send(&ComposerDraft::default()));
        let first = ComposerDraft {
            text: "a".into(),
            ..ComposerDraft::default()
        };
        assert!(gate.should_send(&first));
        assert!(!gate.should_send(&first), "unchanged draft is not resent");
        let second = ComposerDraft {
            text: "ab".into(),
            ..first.clone()
        };
        assert!(gate.should_send(&second));
        gate.mark_consumed();
        assert!(
            !gate.should_send(&ComposerDraft::default()),
            "consumed draft clears back to default without a redundant set_draft"
        );
        assert!(gate.should_send(&first));
    }

    struct FakeServerShared {
        send_calls: std::sync::atomic::AtomicUsize,
        releases: Mutex<HashMap<usize, SendOutcome>>,
        snapshot: Mutex<StateSnapshot>,
    }

    impl FakeServerShared {
        fn new() -> Self {
            Self {
                send_calls: std::sync::atomic::AtomicUsize::new(0),
                releases: Mutex::new(HashMap::new()),
                snapshot: Mutex::new(empty_snapshot()),
            }
        }
    }

    struct FakeCallServer {
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for FakeCallServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn spawn_fake_call_server(
        listener: std::net::TcpListener,
        shared: Arc<FakeServerShared>,
    ) -> FakeCallServer {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        listener
            .set_nonblocking(true)
            .expect("nonblocking fake listener");
        let thread_stop = stop.clone();
        let handle = std::thread::spawn(move || {
            let conn_handles: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>> =
                Arc::new(Mutex::new(Vec::new()));
            while !thread_stop.load(std::sync::atomic::Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let shared = shared.clone();
                        let stop = thread_stop.clone();
                        let join = std::thread::spawn(move || {
                            stream
                                .set_read_timeout(Some(Duration::from_millis(100)))
                                .ok();
                            let mut reader = BufReader::new(stream);
                            let mut line = String::new();
                            let hello: Option<DesktopMessage> = loop {
                                line.clear();
                                match std::io::BufRead::read_line(&mut reader, &mut line) {
                                    Ok(0) => return,
                                    Ok(_) => break serde_json::from_str(line.trim()).ok(),
                                    Err(error)
                                        if matches!(
                                            error.kind(),
                                            std::io::ErrorKind::WouldBlock
                                                | std::io::ErrorKind::TimedOut
                                        ) =>
                                    {
                                        if stop.load(std::sync::atomic::Ordering::SeqCst) {
                                            return;
                                        }
                                    }
                                    Err(_) => return,
                                }
                            };
                            if !matches!(hello, Some(DesktopMessage::Hello { token }) if token == "draft-token")
                            {
                                return;
                            }
                            if write_frame(
                                reader.get_mut(),
                                &ServerMessage::Welcome {
                                    saved_address: None,
                                    build: Some(peno_daemon::local::BUILD_ID.to_owned()),
                                },
                            )
                            .is_err()
                            {
                                return;
                            }
                            loop {
                                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                                    return;
                                }
                                line.clear();
                                let n = match std::io::BufRead::read_line(&mut reader, &mut line) {
                                    Ok(0) => return,
                                    Ok(n) => n,
                                    Err(error)
                                        if matches!(
                                            error.kind(),
                                            std::io::ErrorKind::WouldBlock
                                                | std::io::ErrorKind::TimedOut
                                        ) =>
                                    {
                                        continue;
                                    }
                                    Err(_) => return,
                                };
                                if n == 0 {
                                    return;
                                }
                                let Ok(message) =
                                    serde_json::from_str::<DesktopMessage>(line.trim())
                                else {
                                    continue;
                                };
                                if let DesktopMessage::Call { id, method, .. } = message {
                                    let result = if method == "send_composer" {
                                        let index = shared
                                            .send_calls
                                            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                                            + 1;
                                        let deadline =
                                            std::time::Instant::now() + Duration::from_secs(5);
                                        let outcome = loop {
                                            if let Some(found) =
                                                shared.releases.lock().unwrap().remove(&index)
                                            {
                                                break found;
                                            }
                                            if std::time::Instant::now() > deadline {
                                                break SendOutcome::Rejected {
                                                    reason: "test_timeout".into(),
                                                };
                                            }
                                            std::thread::sleep(Duration::from_millis(5));
                                        };
                                        Ok(serde_json::to_value(outcome).unwrap())
                                    } else {
                                        Ok(json!(null))
                                    };
                                    let snapshot = shared.snapshot.lock().unwrap().clone();
                                    if write_frame(
                                        reader.get_mut(),
                                        &ServerMessage::CallResult {
                                            id,
                                            result,
                                            snapshot: Some(snapshot),
                                        },
                                    )
                                    .is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                        });
                        conn_handles.lock().unwrap().push(join);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for join in conn_handles.lock().unwrap().drain(..) {
                let _ = join.join();
            }
        });
        FakeCallServer {
            stop,
            handle: Some(handle),
        }
    }

    #[derive(Debug)]
    struct SendDraftProbeResult {
        cleared_before_reply: bool,
        still_cleared_after_snapshot: bool,
        restored_on_failure: String,
        second_cleared_before_reply: bool,
        untouched_new_typing_after_failure: String,
        final_draft_empty_after_sent: bool,
        outcomes: Vec<String>,
    }

    type SendDraftTestInput = (
        PathBuf,
        Arc<FakeServerShared>,
        std::sync::mpsc::Sender<SendDraftProbeResult>,
    );
    static SEND_DRAFT_TEST_INPUT: Mutex<Option<SendDraftTestInput>> = Mutex::new(None);

    #[component]
    fn SendDraftProbeRoot() -> impl IntoElement {
        let Some((dir, shared, tx)) = SEND_DRAFT_TEST_INPUT.lock().unwrap().take() else {
            return view();
        };
        let store = Store::build(dir, false);
        let session = store.owner.run(|| SessionModel {
            id: 1,
            history_loading: signal(false),
            meta: signal(SessionMeta {
                title: "New Session".to_owned(),
                title_source: TitleSource::Default,
                title_stage: TitleStage::Seed,
                status: SessionStatus::Idle,
                provider: ProviderKind::Claude,
                session_id: None,
                started: false,
                draft: true,
                model: None,
                permission_mode: PermissionMode::Ask,
                cost_usd: None,
                context_tokens: None,
                context_window: None,
                context_ratio: None,
                updated_at: 0,
                pinned: false,
                archived: false,
                automation_id: None,
                bot_id: None,
                bot_home: false,
            }),
            items: signal(Vec::new()),
            permission: signal(None),
            attention: signal(false),
            models: signal(Vec::new()),
            models_loaded: signal(false),
            permission_modes: signal(Vec::new()),
            draft: signal(ComposerDraft {
                text: "first message".to_owned(),
                ..ComposerDraft::default()
            }),
            slash_commands: signal(Vec::new()),
            stats: signal(SessionStats::default()),
            effort: signal(Default::default()),
            effort_by_model: signal(HashMap::new()),
            title_pending: signal(false),
            active_output: signal(false),
            queue: signal(Vec::new()),
            queue_paused: signal(false),
            can_steer: signal(false),
            steering_id: signal(None),
        });
        drop(store.owner.run(|| {
            spawn(async move {
                let mut outcomes = Vec::new();
                let mut first_fut = std::pin::pin!(store.send_draft_for_session(session, None));
                let cleared_before_reply =
                    tokio::time::timeout(Duration::from_millis(200), &mut first_fut)
                        .await
                        .is_err()
                        && shared.send_calls.load(std::sync::atomic::Ordering::SeqCst) == 1
                        && session.draft.get_untracked().is_empty();
                store.apply_daemon_snapshot(empty_snapshot());
                timer(Duration::from_millis(30)).await;
                let still_cleared_after_snapshot = session.draft.get_untracked().is_empty();
                shared.releases.lock().unwrap().insert(
                    1,
                    SendOutcome::Rejected {
                        reason: "busy".into(),
                    },
                );
                let out1 = (&mut first_fut).await;
                outcomes.push(format!("{out1:?}"));
                let restored_on_failure = session.draft.get_untracked().text;

                session.draft.update(|draft| {
                    draft.text = "second attempt".to_owned();
                });
                let mut second_fut = std::pin::pin!(store.send_draft_for_session(session, None));
                let second_cleared_before_reply =
                    tokio::time::timeout(Duration::from_millis(200), &mut second_fut)
                        .await
                        .is_err()
                        && shared.send_calls.load(std::sync::atomic::Ordering::SeqCst) == 2
                        && session.draft.get_untracked().is_empty();
                session.draft.update(|draft| {
                    draft.text = "typed while sending".to_owned();
                });
                shared.releases.lock().unwrap().insert(
                    2,
                    SendOutcome::Rejected {
                        reason: "busy".into(),
                    },
                );
                let out2 = (&mut second_fut).await;
                outcomes.push(format!("{out2:?}"));
                let untouched_new_typing_after_failure = session.draft.get_untracked().text;

                session.draft.update(|draft| {
                    draft.text = "third message".to_owned();
                });
                shared.releases.lock().unwrap().insert(3, SendOutcome::Sent);
                let out3 = store.send_draft_for_session(session, None).await;
                outcomes.push(format!("{out3:?}"));
                let final_draft_empty_after_sent = session.draft.get_untracked().is_empty();

                let _ = tx.send(SendDraftProbeResult {
                    cleared_before_reply,
                    still_cleared_after_snapshot,
                    restored_on_failure,
                    second_cleared_before_reply,
                    untouched_new_typing_after_failure,
                    final_draft_empty_after_sent,
                    outcomes,
                });
            })
        }));
        view()
    }

    #[test]
    fn send_clears_draft_optimistically_before_reply_and_restores_only_when_still_empty() {
        let dir = temp_test_dir("optimistic-draft");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        write_endpoint_for_listener(&dir, &listener, "draft-token");
        let shared = Arc::new(FakeServerShared::new());
        let server = spawn_fake_call_server(listener, shared.clone());

        let (tx, rx) = std::sync::mpsc::channel();
        *SEND_DRAFT_TEST_INPUT.lock().unwrap() = Some((dir.clone(), shared, tx));
        let mut config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<SendDraftProbeRoot>());
        config.data_dir = Some(dir.clone());
        let app = nsh_testing::Headless::start(config).expect("start headless draft probe");

        let got = rx.recv_timeout(Duration::from_secs(8));
        drop(app);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        let got = got.expect("draft probe completed");
        assert!(
            got.cleared_before_reply,
            "draft must clear before RPC reply: {got:?}"
        );
        assert!(
            got.still_cleared_after_snapshot,
            "snapshot must not resurrect cleared draft"
        );
        assert_eq!(got.restored_on_failure, "first message");
        assert!(got.second_cleared_before_reply, "{got:?}");
        assert_eq!(
            got.untouched_new_typing_after_failure,
            "typed while sending"
        );
        assert!(got.final_draft_empty_after_sent);
        assert_eq!(
            got.outcomes,
            vec![
                r#"Rejected { reason: "busy" }"#,
                r#"Rejected { reason: "busy" }"#,
                "Sent",
            ]
        );
    }
    #[tokio::test]
    async fn subscription_channel_coalesces_pending_snapshots_to_latest() {
        let (channel, mut rx) = SnapshotChannel::new();
        for width in [1.0_f32, 2.0, 3.0] {
            let mut snapshot = empty_snapshot();
            snapshot.sidebar_width = width;
            assert!(channel.publish(Box::new(snapshot)));
        }
        assert!(rx.has_changed().unwrap());
        let latest = rx.borrow_and_update().clone().unwrap();
        assert_eq!(latest.sidebar_width, 3.0);
        assert!(
            !rx.has_changed().unwrap(),
            "no intermediate snapshot is queued"
        );

        drop(rx);
        assert!(channel.is_closed());
        assert!(!channel.publish(Box::new(empty_snapshot())));
    }
}
