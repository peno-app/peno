//! Outbound relay and direct LAN session host: pairing, saved credentials and reconnect loop.

pub mod direct;

mod link_task;
mod pair;

use link_task::*;
use pair::*;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use peno_link::invite::Invite;
use peno_link::link::{MAX_DIRECT_ENDPOINTS, Transport};
use peno_link::session::{self, Credentials, Host, SharedRelay};
use peno_link::{Failure, Identity, Offer, invite, normalize_relay};
use peno_protocol::app::{Interaction, PhoneFrame, Status as LinkStatus, Update, View};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

use crate::api::engine::EngineHandle;
use crate::local::{
    DeviceInfo, DeviceState, FailureKind, HostStatus, ServerMessage, classify_device_phase,
};
use crate::state::{self, HostIdentityState, LinkRecord};

use self::direct::{DirectEvent, DirectHub};

const DIRECT_URL_WAIT: Duration = Duration::from_secs(1);
const RELAY_CANCEL_WAIT: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);

pub enum Control {
    Begin { address: String },
    Confirm,
    Forget,
    ForgetDevice { link_id: u64 },
    SetAlias { link_id: u64, alias: Option<String> },
    RetryDevice { link_id: u64 },
}

pub struct Channels {
    pub out: broadcast::Sender<ServerMessage>,
    pub control: mpsc::UnboundedReceiver<Control>,
    pub engine: EngineHandle,
    pub direct: DirectHub,
    pub direct_events: Option<mpsc::UnboundedReceiver<DirectEvent>>,
    pub devices: watch::Sender<Vec<DeviceInfo>>,
    pub host_name: watch::Receiver<String>,
}

type DirectRoutes = Arc<Mutex<HashMap<String, (u64, mpsc::UnboundedSender<DirectEvent>)>>>;

#[derive(Clone)]
struct DirectBus {
    routes: DirectRoutes,
    next: Arc<AtomicU64>,
}

impl DirectBus {
    fn start(mut source: mpsc::UnboundedReceiver<DirectEvent>) -> Self {
        let bus = Self {
            routes: Arc::new(Mutex::new(HashMap::new())),
            next: Arc::new(AtomicU64::new(1)),
        };
        let dispatch = bus.clone();
        tokio::spawn(async move {
            while let Some(event) = source.recv().await {
                dispatch.dispatch(event);
            }
        });
        bus
    }

    fn subscribe(&self, pairing_id: &str) -> DirectSubscription {
        let (tx, rx) = mpsc::unbounded_channel();
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.routes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(pairing_id.to_owned(), (id, tx));
        DirectSubscription {
            bus: self.clone(),
            pairing_id: pairing_id.to_owned(),
            id,
            rx,
        }
    }

    fn dispatch(&self, event: DirectEvent) {
        if matches!(event, DirectEvent::Disabled) {
            let senders: Vec<_> = self
                .routes
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .values()
                .map(|(_, tx)| tx.clone())
                .collect();
            for tx in senders {
                let _ = tx.send(DirectEvent::Disabled);
            }
            return;
        }
        let pairing_id = match &event {
            DirectEvent::Verify { pairing_id, .. }
            | DirectEvent::Paired { pairing_id, .. }
            | DirectEvent::PairFailed { pairing_id, .. }
            | DirectEvent::Resumed { pairing_id, .. } => pairing_id.clone(),
            DirectEvent::Disabled => return,
        };
        let sender = self
            .routes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&pairing_id)
            .map(|(_, tx)| tx.clone());
        match sender {
            Some(tx) => {
                let _ = tx.send(event);
            }
            None => match event {
                DirectEvent::Verify { reply, .. } => {
                    let _ = reply.send(false);
                }
                DirectEvent::Paired { link, .. } => drop(link),
                _ => {}
            },
        }
    }
}

struct DirectSubscription {
    bus: DirectBus,
    pairing_id: String,
    id: u64,
    rx: mpsc::UnboundedReceiver<DirectEvent>,
}

impl DirectSubscription {
    async fn recv(&mut self) -> Option<DirectEvent> {
        self.rx.recv().await
    }
}

impl Drop for DirectSubscription {
    fn drop(&mut self) {
        let mut routes = self
            .bus
            .routes
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if routes
            .get(&self.pairing_id)
            .is_some_and(|(id, _)| *id == self.id)
        {
            routes.remove(&self.pairing_id);
        }
    }
}

type SharedRelayMap = Arc<tokio::sync::Mutex<HashMap<(String, String, String), SharedRelay>>>;

#[derive(Clone)]
struct RelayPool {
    inner: SharedRelayMap,
    revocations: broadcast::Sender<String>,
    activity: broadcast::Sender<String>,
}

impl Default for RelayPool {
    fn default() -> Self {
        let (revocations, _) = broadcast::channel(64);
        let (activity, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            revocations,
            activity,
        }
    }
}

impl RelayPool {
    fn subscribe_revocations(&self) -> broadcast::Receiver<String> {
        self.revocations.subscribe()
    }

    fn subscribe_activity(&self) -> broadcast::Receiver<String> {
        self.activity.subscribe()
    }

    async fn connect(
        &self,
        relay: &str,
        identity: &Identity,
        token: &str,
    ) -> Result<SharedRelay, Failure> {
        let key = (
            relay.to_owned(),
            identity.device_id.clone(),
            token.to_owned(),
        );
        let mut map = self.inner.lock().await;
        if let Some(connection) = map.get(&key) {
            if connection.is_alive() {
                return Ok(connection.clone());
            }
            map.remove(&key);
        }
        let connection = timeout(
            Duration::from_secs(15),
            session::connect_host_relay(relay, identity, token),
        )
        .await
        .map_err(|_| Failure::Timeout)??;
        let mut revocations = connection.subscribe_revocations();
        let bus = self.revocations.clone();
        tokio::spawn(async move {
            loop {
                match revocations.recv().await {
                    Ok(pairing_id) => {
                        let _ = bus.send(pairing_id);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let mut activity = connection.subscribe_activity();
        let activity_bus = self.activity.clone();
        tokio::spawn(async move {
            loop {
                match activity.recv().await {
                    Ok(pairing_id) => {
                        let _ = activity_bus.send(pairing_id);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        map.insert(key, connection.clone());
        Ok(connection)
    }
}

fn credential_identity(credentials: &Credentials) -> Identity {
    Identity {
        device_id: credentials.device_id.clone(),
        public_key: credentials.public_key.clone(),
        private_key: credentials.private_key.clone(),
    }
}

async fn unpair_via_pool(pool: &RelayPool, credentials: &Credentials) {
    if credentials.url.is_empty() || credentials.token.is_empty() {
        return;
    }
    let identity = credential_identity(credentials);
    if let Ok(connection) = pool
        .connect(&credentials.url, &identity, &credentials.token)
        .await
    {
        let _ = timeout(
            Duration::from_secs(2),
            connection.unpair(&credentials.pairing_id),
        )
        .await;
    }
}

enum PairCommand {
    Confirm,
    Cancel,
}

#[allow(clippy::large_enum_variant)]
enum TaskEvent {
    Pair { task_id: u64, event: PairTaskEvent },
    Link(LinkEvent),
}

#[allow(clippy::large_enum_variant)]
enum PairTaskEvent {
    Invitation { ticket: String },
    Verify { code: String },
    Confirmed,
    Completed { outcome: PairOutcome },
}

#[allow(clippy::large_enum_variant)]
enum PairOutcome {
    Paired {
        link: Host,
        credentials: Credentials,
    },
    Cancelled,
    Failed(Failure),
}

enum LinkCommand {
    Forget,
    Retry,
}

enum LinkEvent {
    State {
        link_id: u64,
        state: DeviceState,
        transport: Option<String>,
    },
    Attempt {
        link_id: u64,
        failure: Option<FailureKind>,
    },
    Reset {
        link_id: u64,
    },
    DeviceIdentity {
        link_id: u64,
        name: String,
        model: Option<String>,
        os: Option<String>,
        os_version: Option<String>,
    },
    DeviceName {
        link_id: u64,
        name: Option<String>,
    },
    Latency {
        link_id: u64,
        rtt_ms: u32,
    },
    Removed {
        link_id: u64,
        failure: Option<Failure>,
    },
}

struct PendingPair {
    task_id: u64,
    commands: mpsc::UnboundedSender<PairCommand>,
}

#[derive(Default)]
struct DeviceRuntime {
    state: DeviceState,
    reconnect_attempts: u32,
    last_connected_at_ms: Option<i64>,
    last_failure: Option<FailureKind>,
    transport: Option<String>,
    latency_ms: Option<u32>,
    latency_at_ms: Option<i64>,
}

fn save_links_checked(dir: &std::path::Path, links: &[LinkRecord]) -> std::io::Result<()> {
    match state::save_links(dir, links) {
        Ok(()) => Ok(()),
        Err(first) => {
            log::warn!("peno-daemon: failed to save links.json, retrying: {first}");
            if let Err(second) = state::save_links(dir, links) {
                log::error!("peno-daemon: failed to persist links.json: {second}");
                return Err(second);
            }
            Ok(())
        }
    }
}

fn save_identity_checked(
    dir: &std::path::Path,
    host: &state::HostIdentityState,
) -> std::io::Result<()> {
    match state::save_identity(dir, host) {
        Ok(()) => Ok(()),
        Err(first) => {
            log::warn!("peno-daemon: failed to save identity.json, retrying: {first}");
            if let Err(second) = state::save_identity(dir, host) {
                log::error!("peno-daemon: failed to persist identity.json: {second}");
                return Err(second);
            }
            Ok(())
        }
    }
}

fn persist_link_removal(
    dir: &std::path::Path,
    links: &[LinkRecord],
    link_id: u64,
) -> std::io::Result<Option<Vec<LinkRecord>>> {
    if !links.iter().any(|link| link.link_id == link_id) {
        return Ok(None);
    }
    let next: Vec<LinkRecord> = links
        .iter()
        .filter(|link| link.link_id != link_id)
        .cloned()
        .collect();
    save_links_checked(dir, &next)?;
    Ok(Some(next))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn transport_label(transport: Transport) -> String {
    match transport {
        Transport::Relay => "relay".to_owned(),
        Transport::Direct => "direct".to_owned(),
    }
}

enum ConfirmTarget {
    Relay(oneshot::Sender<()>),
    Direct(oneshot::Sender<bool>),
}

type ConfirmSlot = Arc<Mutex<Option<ConfirmTarget>>>;

fn is_permanent(failure: Failure) -> bool {
    matches!(
        failure,
        Failure::Address
            | Failure::Invitation
            | Failure::Mismatch
            | Failure::Protocol
            | Failure::Cancelled
    )
}

fn approval_key(view: &View) -> Option<String> {
    match view {
        View::Conversation {
            interaction: Some(Interaction::Approval { request_id, .. }),
            ..
        } => Some(request_id.clone()),
        View::Workspaces {
            active, workspaces, ..
        } => workspaces
            .iter()
            .find(|w| w.id == *active)?
            .sessions
            .iter()
            .find(|session| session.status == LinkStatus::Approval)
            .map(|session| format!("session:{}", session.id)),
        View::Sessions { sessions, .. } => sessions
            .iter()
            .find(|session| session.status == LinkStatus::Approval)
            .map(|session| format!("session:{}", session.id)),
        _ => None,
    }
}

fn send_status(out: &broadcast::Sender<ServerMessage>, status: HostStatus) {
    let _ = out.send(ServerMessage::Status { status });
}

fn send_message(out: &broadcast::Sender<ServerMessage>, message: ServerMessage) {
    let _ = out.send(message);
}

fn remaining_until(expires_at: i64) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    Duration::from_secs((expires_at - now).max(0) as u64)
}

fn build_invitation(
    identity: &Identity,
    offer: &Offer,
    relay: Option<&str>,
    direct: &[String],
) -> Result<String, Failure> {
    let invite = Invite {
        host: identity.device_id.clone(),
        key: identity.public_key.clone(),
        pairing: offer.pairing_id.clone(),
        code: offer.code.clone(),
        secret: offer.secret.clone(),
        relay: relay.map(str::to_owned),
        direct: direct.to_vec(),
    };
    invite::encode(&invite).map_err(|_| Failure::Invitation)
}

async fn stop_relay(
    cancel: &mut Option<oneshot::Sender<()>>,
    handle: &mut Option<tokio::task::JoinHandle<()>>,
) {
    if let Some(tx) = cancel.take() {
        let _ = tx.send(());
    }
    if let Some(handle) = handle.take() {
        let _ = timeout(RELAY_CANCEL_WAIT, handle).await;
    }
}

fn clear_confirm(confirm: &ConfirmSlot, direct_only: bool) {
    let mut slot = confirm.lock().unwrap_or_else(|error| error.into_inner());
    if direct_only {
        if matches!(&*slot, Some(ConfirmTarget::Direct(_))) {
            *slot = None;
        }
    } else if matches!(&*slot, Some(ConfirmTarget::Relay(_))) {
        *slot = None;
    }
}

fn sanitize_phone_text(raw: &str, max_chars: usize) -> Option<String> {
    let trimmed: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn sanitize_phone_name(raw: &str) -> Option<String> {
    sanitize_phone_text(raw, 64)
}

/// 0 = placeholder, 1 = generic device type, 2 = descriptive name.
fn phone_name_specificity(name: &str) -> u8 {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "手机"
            | "phone"
            | "iphone"
            | "ipad"
            | "ipod"
            | "android"
            | "mobile"
            | "mobile device"
            | "unknown"
    ) {
        return 1;
    }
    if lower.starts_with("mobile ") {
        let numbers = trimmed
            .split(|ch: char| !ch.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .count();
        if numbers >= 3 {
            return 0;
        }
    }
    2
}

fn upgrade_device_name(current: Option<&str>, incoming: &str) -> Option<String> {
    let specific = phone_name_specificity(incoming) > current.map_or(0, phone_name_specificity);
    specific.then(|| incoming.to_owned())
}

async fn obtain_shared_relay(
    dir: &std::path::Path,
    host: &mut HostIdentityState,
    direct: &DirectHub,
    pool: &RelayPool,
    relay_url: &str,
) -> Result<SharedRelay, Failure> {
    let existing = host.relay_tokens.get(relay_url).cloned();
    if let Some(token) = existing.as_deref().filter(|token| !token.is_empty()) {
        match pool.connect(relay_url, &host.identity, token).await {
            Ok(connection) => return Ok(connection),
            Err(Failure::Invitation | Failure::Rejected) => {}
            Err(error) => return Err(error),
        }
    }
    let mut identity = host.identity.clone();
    let token = timeout(
        Duration::from_secs(10),
        session::ensure_relay_token(relay_url, &mut identity, existing.as_deref()),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    host.identity = identity.clone();
    host.relay_tokens
        .insert(relay_url.to_owned(), token.clone());
    direct.set_identity(identity.clone());
    if let Err(error) = save_identity_checked(dir, host) {
        log::error!("peno-daemon: relay token identity save failed: {error}");
    }
    timeout(
        Duration::from_secs(15),
        pool.connect(relay_url, &identity, &token),
    )
    .await
    .map_err(|_| Failure::Timeout)?
}

pub async fn run_host(dir: std::path::PathBuf, initial: Vec<LinkRecord>, channels: Channels) {
    if let Some(failure) = drive_host(dir, initial, channels).await {
        log::error!("peno-daemon: link host stopped: {failure:?}");
    }
}

struct Runtime {
    dir: PathBuf,
    engine: EngineHandle,
    direct: DirectHub,
    out: broadcast::Sender<ServerMessage>,
    devices: watch::Sender<Vec<DeviceInfo>>,
    host_name: watch::Receiver<String>,
    pool: RelayPool,
    bus: DirectBus,
    events_tx: mpsc::UnboundedSender<TaskEvent>,
    events_rx: mpsc::UnboundedReceiver<TaskEvent>,
    links: Vec<LinkRecord>,
    device_states: HashMap<u64, DeviceRuntime>,
    link_commands: HashMap<u64, mpsc::UnboundedSender<LinkCommand>>,
    pending: Option<PendingPair>,
    next_pair_id: u64,
    tasks: JoinSet<()>,
}

impl Runtime {
    fn publish_devices(&self) {
        let now = now_ms();
        let devices: Vec<DeviceInfo> = self
            .links
            .iter()
            .map(|link| {
                let runtime = self.device_states.get(&link.link_id);
                let state = runtime.map_or(DeviceState::Reconnecting, |item| item.state);
                let reconnect_attempts = runtime.map_or(0, |item| item.reconnect_attempts);
                let last_connected_at_ms = runtime.and_then(|item| item.last_connected_at_ms);
                let last_failure = runtime.and_then(|item| item.last_failure);
                DeviceInfo {
                    link_id: link.link_id,
                    pairing_id: link.credentials.pairing_id.clone(),
                    name: link
                        .custom_device_name
                        .clone()
                        .or_else(|| link.device_name.clone()),
                    name_custom: link.custom_device_name.is_some(),
                    model: link.device_model.clone(),
                    os: link.os_name.clone(),
                    os_version: link.os_version.clone(),
                    alias: link.alias.clone(),
                    state,
                    phase: classify_device_phase(
                        state,
                        reconnect_attempts,
                        last_connected_at_ms,
                        last_failure,
                        now,
                    ),
                    reconnect_attempts,
                    last_connected_at_ms,
                    last_failure,
                    transport: runtime.and_then(|item| item.transport.clone()),
                    latency_ms: runtime.and_then(|item| item.latency_ms),
                    latency_at_ms: runtime.and_then(|item| item.latency_at_ms),
                }
            })
            .collect();
        let _ = self.devices.send(devices);
    }

    fn spawn_link(&mut self, info: LinkRecord, initial: Option<Host>) {
        let (commands_tx, commands_rx) = mpsc::unbounded_channel();
        self.link_commands.insert(info.link_id, commands_tx);
        self.tasks.spawn(link_task(
            info,
            initial,
            commands_rx,
            self.events_tx.clone(),
            self.engine.clone(),
            self.pool.clone(),
            self.bus.clone(),
            self.host_name.clone(),
        ));
    }

    fn remove_link(&mut self, link_id: u64, notify_task: bool) -> bool {
        let Some(index) = self.links.iter().position(|link| link.link_id == link_id) else {
            return false;
        };
        let next_links = match persist_link_removal(&self.dir, &self.links, link_id) {
            Ok(Some(next)) => next,
            Ok(None) => return false,
            Err(error) => {
                log::error!(
                    "peno-daemon: keeping device {link_id} because unpair failed to save links.json: {error}"
                );
                return false;
            }
        };
        let info = self.links.remove(index);
        self.links = next_links;
        self.device_states.remove(&link_id);
        self.direct.remove_pairing(&info.credentials.pairing_id);
        self.engine.clear_mobile(link_id);
        if let Some(commands) = self.link_commands.remove(&link_id)
            && notify_task
        {
            let _ = commands.send(LinkCommand::Forget);
        }
        self.publish_devices();
        true
    }

    fn forget_all_links(&mut self) {
        let ids: Vec<u64> = self.links.iter().map(|link| link.link_id).collect();
        for link_id in ids {
            self.remove_link(link_id, true);
        }
        if self.pending.is_none() {
            send_status(&self.out, HostStatus::Off);
        }
    }

    fn handle_control(&mut self, control: Control) {
        match control {
            Control::Begin { address } => {
                if self.pending.is_some() {
                    return;
                }
                self.next_pair_id += 1;
                let task_id = self.next_pair_id;
                let (commands, commands_rx) = mpsc::unbounded_channel();
                self.pending = Some(PendingPair { task_id, commands });
                send_status(&self.out, HostStatus::Connecting);
                self.tasks.spawn(pair_task(
                    self.dir.clone(),
                    address,
                    task_id,
                    commands_rx,
                    self.events_tx.clone(),
                    self.engine.clone(),
                    self.direct.clone(),
                    self.pool.clone(),
                    self.bus.clone(),
                ));
            }
            Control::Confirm => {
                if let Some(pending) = &self.pending {
                    let _ = pending.commands.send(PairCommand::Confirm);
                }
            }
            Control::Forget => {
                if let Some(pending) = &self.pending {
                    let _ = pending.commands.send(PairCommand::Cancel);
                } else {
                    self.forget_all_links();
                }
            }
            Control::ForgetDevice { link_id } => {
                if self.remove_link(link_id, true)
                    && self.links.is_empty()
                    && self.pending.is_none()
                {
                    send_status(&self.out, HostStatus::Off);
                }
            }
            Control::SetAlias { link_id, alias } => {
                let alias = alias.as_deref().and_then(sanitize_phone_name);
                if let Some(link) = self.links.iter_mut().find(|link| link.link_id == link_id)
                    && link.alias != alias
                {
                    let previous_alias = link.alias.clone();
                    link.alias = alias;
                    if let Err(error) = save_links_checked(&self.dir, &self.links) {
                        log::error!("peno-daemon: reverting alias because save failed: {error}");
                        if let Some(link) =
                            self.links.iter_mut().find(|link| link.link_id == link_id)
                        {
                            link.alias = previous_alias;
                        }
                    }
                    self.publish_devices();
                }
            }
            Control::RetryDevice { link_id } => {
                if let Some(commands) = self.link_commands.get(&link_id) {
                    let _ = commands.send(LinkCommand::Retry);
                }
            }
        }
    }

    fn handle_pair_event(&mut self, task_id: u64, event: PairTaskEvent) {
        if self.pending.as_ref().map(|pending| pending.task_id) != Some(task_id) {
            return;
        }
        match event {
            PairTaskEvent::Invitation { ticket } => {
                send_message(&self.out, ServerMessage::Invitation { ticket });
            }
            PairTaskEvent::Verify { code } => {
                send_message(&self.out, ServerMessage::Verify { code });
            }
            PairTaskEvent::Confirmed => {
                send_status(&self.out, HostStatus::Confirmed);
            }
            PairTaskEvent::Completed { outcome } => {
                self.pending = None;
                match outcome {
                    PairOutcome::Paired { link, credentials } => {
                        let link_id = self
                            .links
                            .iter()
                            .map(|link| link.link_id)
                            .max()
                            .unwrap_or(0)
                            + 1;
                        let info = LinkRecord {
                            link_id,
                            credentials,
                            device_name: None,
                            custom_device_name: None,
                            device_model: None,
                            os_name: None,
                            os_version: None,
                            alias: None,
                        };
                        self.links.push(info.clone());
                        self.device_states.insert(
                            link_id,
                            DeviceRuntime {
                                state: DeviceState::Online,
                                last_connected_at_ms: Some(now_ms()),
                                transport: Some(transport_label(link.transport())),
                                ..Default::default()
                            },
                        );
                        if save_links_checked(&self.dir, &self.links).is_err() {
                            log::error!(
                                "peno-daemon: pairing for device {link_id} was not persisted; rolling back"
                            );
                            self.links.retain(|entry| entry.link_id != link_id);
                            self.device_states.remove(&link_id);
                            self.direct.remove_pairing(&info.credentials.pairing_id);
                            self.publish_devices();
                            send_status(
                                &self.out,
                                HostStatus::Failed {
                                    failure: crate::local::FailureKind::Protocol,
                                },
                            );
                            return;
                        }
                        self.publish_devices();
                        self.spawn_link(info, Some(link));
                        send_status(&self.out, HostStatus::Online);
                    }
                    PairOutcome::Cancelled => {
                        send_status(&self.out, HostStatus::Off);
                    }
                    PairOutcome::Failed(failure) => {
                        send_status(
                            &self.out,
                            HostStatus::Failed {
                                failure: failure.into(),
                            },
                        );
                    }
                }
            }
        }
    }

    fn handle_link_event(&mut self, event: LinkEvent) {
        match event {
            LinkEvent::State {
                link_id,
                state,
                transport,
            } => {
                if !self.links.iter().any(|link| link.link_id == link_id) {
                    return;
                }
                let runtime = self.device_states.entry(link_id).or_default();
                runtime.state = state;
                runtime.latency_ms = None;
                runtime.latency_at_ms = None;
                if let Some(transport) = transport {
                    runtime.transport = Some(transport);
                }
                if state == DeviceState::Online {
                    runtime.reconnect_attempts = 0;
                    runtime.last_failure = None;
                    runtime.last_connected_at_ms = Some(now_ms());
                }
                self.publish_devices();
                if self.pending.is_none() && self.links.len() == 1 {
                    match state {
                        DeviceState::Online => send_status(&self.out, HostStatus::Online),
                        DeviceState::Reconnecting => {
                            send_status(&self.out, HostStatus::Reconnecting)
                        }
                    }
                }
            }
            LinkEvent::Attempt { link_id, failure } => {
                let Some(runtime) = self.device_states.get_mut(&link_id) else {
                    return;
                };
                runtime.reconnect_attempts = runtime.reconnect_attempts.saturating_add(1);
                runtime.last_failure = failure;
                self.publish_devices();
            }
            LinkEvent::Reset { link_id } => {
                let Some(runtime) = self.device_states.get_mut(&link_id) else {
                    return;
                };
                runtime.reconnect_attempts = 0;
                runtime.last_failure = None;
                self.publish_devices();
            }
            LinkEvent::Latency { link_id, rtt_ms } => {
                let Some(runtime) = self.device_states.get_mut(&link_id) else {
                    return;
                };
                if runtime.state != DeviceState::Online {
                    return;
                }
                runtime.latency_ms = Some(rtt_ms);
                runtime.latency_at_ms = Some(now_ms());
                self.publish_devices();
            }
            LinkEvent::DeviceIdentity {
                link_id,
                name,
                model,
                os,
                os_version,
            } => {
                let name = sanitize_phone_name(&name);
                let model = model
                    .as_deref()
                    .and_then(|raw| sanitize_phone_text(raw, 64));
                let os = os.as_deref().and_then(|raw| sanitize_phone_text(raw, 32));
                let os_version = os_version
                    .as_deref()
                    .and_then(|raw| sanitize_phone_text(raw, 32));
                let Some(link) = self.links.iter_mut().find(|link| link.link_id == link_id) else {
                    return;
                };
                let mut changed = false;
                if let Some(name) = name
                    && let Some(name) = upgrade_device_name(link.device_name.as_deref(), &name)
                    && link.device_name.as_deref() != Some(name.as_str())
                {
                    link.device_name = Some(name);
                    changed = true;
                }
                if model.is_some() && link.device_model != model {
                    link.device_model = model;
                    changed = true;
                }
                if os.is_some() && link.os_name != os {
                    link.os_name = os;
                    changed = true;
                }
                if os_version.is_some() && link.os_version != os_version {
                    link.os_version = os_version;
                    changed = true;
                }
                if changed {
                    let _ = save_links_checked(&self.dir, &self.links);
                    self.publish_devices();
                }
            }
            LinkEvent::DeviceName { link_id, name } => {
                let name = name.as_deref().and_then(sanitize_phone_name);
                let Some(link) = self.links.iter_mut().find(|link| link.link_id == link_id) else {
                    return;
                };
                if link.custom_device_name == name {
                    return;
                }
                let previous = link.custom_device_name.clone();
                link.custom_device_name = name;
                if let Err(error) = save_links_checked(&self.dir, &self.links) {
                    log::error!(
                        "peno-daemon: reverting custom device name because save failed: {error}"
                    );
                    if let Some(link) = self.links.iter_mut().find(|link| link.link_id == link_id) {
                        link.custom_device_name = previous;
                    }
                }
                self.publish_devices();
            }
            LinkEvent::Removed { link_id, failure } => {
                if self.remove_link(link_id, false) {
                    if let Some(failure) = failure {
                        send_status(
                            &self.out,
                            HostStatus::Failed {
                                failure: failure.into(),
                            },
                        );
                    } else if self.links.is_empty() && self.pending.is_none() {
                        send_status(&self.out, HostStatus::Off);
                    }
                }
            }
        }
    }

    async fn run(mut self, mut control: mpsc::UnboundedReceiver<Control>) {
        let initial_links = self.links.clone();
        self.publish_devices();
        for info in initial_links {
            self.spawn_link(info, None);
        }
        #[allow(clippy::large_enum_variant)]
        enum LoopEvent {
            Control(Option<Control>),
            Task(Option<TaskEvent>),
            Joined,
        }
        loop {
            let event = tokio::select! {
                control = control.recv() => LoopEvent::Control(control),
                task = self.events_rx.recv() => LoopEvent::Task(task),
                joined = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    if let Some(Err(error)) = joined {
                        log::error!("peno-daemon: link task failed: {error}");
                    }
                    LoopEvent::Joined
                }
            };
            match event {
                LoopEvent::Control(Some(control)) => self.handle_control(control),
                LoopEvent::Control(None) => break,
                LoopEvent::Task(Some(TaskEvent::Pair { task_id, event })) => {
                    self.handle_pair_event(task_id, event);
                }
                LoopEvent::Task(Some(TaskEvent::Link(event))) => self.handle_link_event(event),
                LoopEvent::Task(None) => break,
                LoopEvent::Joined => {}
            }
        }
        self.tasks.abort_all();
    }
}

async fn drive_host(
    dir: std::path::PathBuf,
    initial: Vec<LinkRecord>,
    channels: Channels,
) -> Option<Failure> {
    if state::load_identity(&dir).is_err() {
        return Some(Failure::Transport);
    }
    let Channels {
        out,
        control,
        engine,
        direct,
        direct_events,
        devices,
        host_name,
    } = channels;
    let direct_events = direct_events.expect("direct event receiver");
    let bus = DirectBus::start(direct_events);
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let mut device_states = HashMap::new();
    for link in &initial {
        device_states.insert(link.link_id, DeviceRuntime::default());
    }
    let runtime = Runtime {
        dir,
        engine,
        direct,
        out,
        devices,
        host_name,
        pool: RelayPool::default(),
        bus,
        events_tx,
        events_rx,
        links: initial,
        device_states,
        link_commands: HashMap::new(),
        pending: None,
        next_pair_id: 0,
        tasks: JoinSet::new(),
    };
    runtime.run(control).await;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_name_specificity_ranks_placeholders_below_personal_names() {
        assert_eq!(phone_name_specificity("  "), 0);
        assert_eq!(phone_name_specificity("Mobile 12 25 2026"), 0);
        assert_eq!(phone_name_specificity("iPhone"), 1);
        assert_eq!(phone_name_specificity("iPad"), 1);
        assert_eq!(phone_name_specificity("手机"), 1);
        assert_eq!(phone_name_specificity("Work iPhone"), 2);
        assert_eq!(phone_name_specificity("Peno Phone"), 2);
    }

    #[test]
    fn device_name_only_upgrades_and_never_downgrades() {
        assert_eq!(
            upgrade_device_name(None, "iPhone").as_deref(),
            Some("iPhone")
        );
        assert_eq!(
            upgrade_device_name(Some("iPhone"), "Work iPhone").as_deref(),
            Some("Work iPhone")
        );
        assert_eq!(upgrade_device_name(Some("Work iPhone"), "iPhone"), None);
        assert_eq!(
            upgrade_device_name(Some("Work iPhone"), "Mobile 12 25 2026"),
            None
        );
        assert_eq!(upgrade_device_name(Some("Work iPhone"), "iPhone"), None);
    }

    #[test]
    fn sanitize_phone_text_trims_limits_and_drops_controls() {
        assert_eq!(
            sanitize_phone_name("  Work iPhone  "),
            Some("Work iPhone".into())
        );
        assert_eq!(sanitize_phone_name("bad\nname"), Some("badname".into()));
        assert_eq!(sanitize_phone_name("   "), None);
        assert_eq!(sanitize_phone_text("iOS", 32), Some("iOS".into()));
        assert_eq!(
            sanitize_phone_text(&"x".repeat(40), 32),
            Some("x".repeat(32))
        );
    }

    #[test]
    fn link_removal_does_not_report_success_when_disk_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let record = LinkRecord {
            link_id: 3,
            credentials: peno_link::Credentials {
                url: "ws://127.0.0.1:1/v2/ws".into(),
                device_id: "host_01".into(),
                token: "token".into(),
                private_key: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                public_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                pairing_id: "pair_01".into(),
                peer_id: "mobile_01".into(),
                peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                direct: Vec::new(),
                last_direct: None,
            },
            device_name: None,
            custom_device_name: None,
            device_model: None,
            os_name: None,
            os_version: None,
            alias: None,
        };
        state::save_links(dir.path(), std::slice::from_ref(&record)).unwrap();
        // Block atomic replacement. The mirror must remain available for recovery.
        let temp_blocker = state::links_path(dir.path());
        std::fs::remove_file(&temp_blocker).unwrap();
        std::fs::create_dir(&temp_blocker).unwrap();

        let result = persist_link_removal(dir.path(), std::slice::from_ref(&record), 3);
        assert!(result.is_err(), "failed disk write must surface as Err");
        assert_eq!(state::load_links(dir.path()), vec![record.clone()]);
        // Original in-memory list must be left untouched by the caller on Err.

        std::fs::remove_dir(&temp_blocker).unwrap();
        let removed = persist_link_removal(dir.path(), &[record], 3)
            .unwrap()
            .expect("link exists");
        assert!(removed.is_empty());
        assert!(state::load_links(dir.path()).is_empty());
    }
}
