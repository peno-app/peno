//! Link v2 sessions: pairing, resume, Noise channels and device revocation
//! over the relay and direct LAN transports.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use peno_protocol::app;
use peno_protocol::link::{
    self, Data, DirectClientFrame, DirectHostFrame, DirectMode, Hello, InviteError, PairHandshake,
    PairState, Pairing, Request, Response, Role,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use snow::{Builder, HandshakeState, TransportState};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::time::timeout;

use crate::discovery;
use crate::endpoint;
use crate::identity::Identity;
use crate::invite::{self, Invite};
use crate::pairing::offer_deadline;
use crate::transport::direct::Connection;
use crate::transport::relay::{self, Socket};
use crate::transport::{decode_payload, encode_payload, failure_for_error};

pub use peno_protocol::link::{MAX_FRAME_BYTES, READY, REJECT, Transport, prologue};

pub const NOISE_PARAMS: &str = "Noise_KKpsk0_25519_ChaChaPoly_SHA256";
pub const MAX_HANDSHAKE_BYTES: usize = 256;

const SETUP: Duration = Duration::from_secs(15);
const PAIR: Duration = Duration::from_secs(300);
const RESUME: Duration = Duration::from_secs(6);
const DIRECT_TOTAL: Duration = Duration::from_millis(600);
const DIRECT_ATTEMPT: Duration = Duration::from_millis(300);
const DIRECT_DISCOVER: Duration = Duration::from_millis(300);
const OUTBOUND_QUEUE_CAPACITY: usize = 256;
const ROUTE_QUEUE_CAPACITY: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    Address,
    Invitation,
    Transport,
    Tls,
    Timeout,
    PeerOffline,
    RateLimited,
    Rejected,
    Protocol,
    Mismatch,
    Cancelled,
}

/// Format the first four Noise handshake hash bytes as the user-compared SAS.
pub fn sas(hash: &[u8]) -> Option<String> {
    let bytes: [u8; 4] = hash.get(..4)?.try_into().ok()?;
    Some(format!(
        "{:02X}{:02X} {:02X}{:02X}",
        bytes[0], bytes[1], bytes[2], bytes[3]
    ))
}

pub fn handshake_size_valid(decoded_len: usize) -> bool {
    (1..=MAX_HANDSHAKE_BYTES).contains(&decoded_len)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub pairing_id: String,
    pub code: String,
    pub secret: String,
    pub expires_at: i64,
}

impl Offer {
    pub fn new() -> Result<Self, Failure> {
        Ok(Self {
            pairing_id: random_id()?,
            code: random_code()?,
            secret: URL_SAFE_NO_PAD.encode(random_bytes::<32>()?),
            expires_at: offer_deadline(now_secs()?),
        })
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    pub url: String,
    pub device_id: String,
    pub token: String,
    pub private_key: String,
    pub public_key: String,
    pub pairing_id: String,
    pub peer_id: String,
    pub peer_key: String,
    pub secret: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_direct: Option<String>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("url", &self.url)
            .field("device_id", &self.device_id)
            .field("token", &"<redacted>")
            .field("private_key", &"<redacted>")
            .field("public_key", &self.public_key)
            .field("pairing_id", &self.pairing_id)
            .field("peer_id", &self.peer_id)
            .field("peer_key", &self.peer_key)
            .field("secret", &"<redacted>")
            .field("direct", &self.direct)
            .field("last_direct", &self.last_direct)
            .finish()
    }
}

pub type Host = Channel<app::Update, app::HostFrame>;
pub type Phone = Channel<app::Query, app::Update>;

enum Wire {
    Relay(Socket),
    SharedRelay {
        relay: SharedRelay,
        route: RelayRoute,
    },
    Direct {
        conn: Connection,
        role: Role,
    },
}

pub struct Channel<Out, In> {
    wire: Wire,
    pairing_id: String,
    cipher: TransportState,
    direction: PhantomData<(Out, In)>,
    push_supported: bool,
    pending: VecDeque<In>,
    direct_url: Option<String>,
}

impl<Out, In> Channel<Out, In> {
    fn from_parts(
        wire: Wire,
        pairing_id: String,
        cipher: TransportState,
        push_supported: bool,
        direct_url: Option<String>,
    ) -> Self {
        Self {
            wire,
            pairing_id,
            cipher,
            direction: PhantomData,
            push_supported,
            pending: VecDeque::new(),
            direct_url,
        }
    }

    pub fn transport(&self) -> Transport {
        match &self.wire {
            Wire::Relay(_) | Wire::SharedRelay { .. } => Transport::Relay,
            Wire::Direct { .. } => Transport::Direct,
        }
    }

    pub fn direct_url(&self) -> Option<&str> {
        self.direct_url.as_deref()
    }

    pub fn push_supported(&self) -> bool {
        self.push_supported && matches!(&self.wire, Wire::Relay(_) | Wire::SharedRelay { .. })
    }

    pub(crate) async fn close(&mut self) {
        match &mut self.wire {
            Wire::Relay(socket) => {
                let _ = socket.close(None).await;
            }
            Wire::SharedRelay { .. } => {}
            Wire::Direct { conn, .. } => conn.close().await,
        }
    }

    pub(crate) async fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        if bytes.len() > app::MAX_FRAME_BYTES {
            return Err(Failure::Protocol);
        }
        let mut sealed = vec![0; bytes.len() + 16];
        let len = self
            .cipher
            .write_message(bytes, &mut sealed)
            .map_err(|_| Failure::Protocol)?;
        let payload = encode_payload(&sealed[..len]);
        timeout(SETUP, async {
            match &mut self.wire {
                Wire::Relay(socket) => {
                    relay::send_request(
                        socket,
                        Request::Data(Data {
                            pairing_id: self.pairing_id.clone(),
                            payload,
                            droppable: None,
                        }),
                    )
                    .await
                }
                Wire::SharedRelay { relay, .. } => {
                    relay
                        .send_frame(Request::Data(Data {
                            pairing_id: self.pairing_id.clone(),
                            payload,
                            droppable: None,
                        }))
                        .await
                }
                Wire::Direct {
                    conn,
                    role: Role::Host,
                } => conn.send_host(DirectHostFrame::Data { payload }).await,
                Wire::Direct {
                    conn,
                    role: Role::Mobile,
                } => conn.send_client(DirectClientFrame::Data { payload }).await,
            }
        })
        .await
        .map_err(|_| Failure::Timeout)?
    }

    async fn next_payload(&mut self) -> Result<String, Failure> {
        loop {
            match &mut self.wire {
                Wire::Relay(socket) => match relay::read(socket).await? {
                    Response::Data(data) if data.pairing_id == self.pairing_id => {
                        return Ok(data.payload);
                    }
                    Response::Data(_) => continue,
                    Response::SpliceStatus { pairing_id, online }
                        if pairing_id == self.pairing_id =>
                    {
                        if online {
                            continue;
                        }
                        return Err(Failure::PeerOffline);
                    }
                    Response::Unpaired { .. } => return Err(Failure::Invitation),
                    _ => return Err(Failure::Protocol),
                },
                Wire::SharedRelay { route, .. } => match route.recv().await? {
                    Response::Data(data) if data.pairing_id == self.pairing_id => {
                        return Ok(data.payload);
                    }
                    Response::Data(_) => continue,
                    Response::SpliceStatus { pairing_id, online }
                        if pairing_id == self.pairing_id =>
                    {
                        if online {
                            continue;
                        }
                        return Err(Failure::PeerOffline);
                    }
                    Response::Unpaired { .. } => return Err(Failure::Invitation),
                    _ => return Err(Failure::Protocol),
                },
                Wire::Direct {
                    conn,
                    role: Role::Host,
                } => match conn.recv_client().await? {
                    DirectClientFrame::Data { payload } => return Ok(payload),
                    _ => return Err(Failure::Protocol),
                },
                Wire::Direct {
                    conn,
                    role: Role::Mobile,
                } => match conn.recv_host().await? {
                    DirectHostFrame::Data { payload } => return Ok(payload),
                    _ => return Err(Failure::Protocol),
                },
            }
        }
    }

    pub(crate) async fn receive_bytes(&mut self) -> Result<Vec<u8>, Failure> {
        let payload = self.next_payload().await?;
        self.decrypt_payload(&payload)
    }

    fn decrypt_payload(&mut self, payload: &str) -> Result<Vec<u8>, Failure> {
        let sealed = decode_payload(payload).ok_or(Failure::Protocol)?;
        if !(16..=app::MAX_FRAME_BYTES + 16).contains(&sealed.len()) {
            return Err(Failure::Protocol);
        }
        let mut bytes = vec![0; sealed.len()];
        let len = self
            .cipher
            .read_message(&sealed, &mut bytes)
            .map_err(|_| Failure::Mismatch)?;
        bytes.truncate(len);
        Ok(bytes)
    }

    pub async fn unpair(&mut self) {
        match &mut self.wire {
            Wire::Relay(socket) => {
                let _ = timeout(
                    SETUP,
                    relay::send_request(
                        socket,
                        Request::Unpair {
                            pairing_id: self.pairing_id.clone(),
                        },
                    ),
                )
                .await;
            }
            Wire::SharedRelay { relay, .. } => {
                let _ = timeout(SETUP, relay.unpair(&self.pairing_id)).await;
            }
            Wire::Direct { .. } => self.close().await,
        }
    }
}

impl Phone {
    pub async fn send_aux(&mut self, frame: &app::PhoneFrame) -> Result<(), Failure> {
        self.send_bytes(&serde_json::to_vec(frame).map_err(|_| Failure::Protocol)?)
            .await
    }

    /// Register this phone's push token with the relay, if supported.
    pub async fn register_push(&mut self, token: &str) -> Result<(), Failure> {
        match timeout(
            SETUP,
            self.control(Request::PushRegister {
                push_token: token.into(),
            }),
        )
        .await
        .map_err(|_| Failure::Timeout)??
        {
            Response::PushRegistered {} => Ok(()),
            _ => Err(Failure::Protocol),
        }
    }
}

impl<Out: Serialize, In: DeserializeOwned> Channel<Out, In> {
    pub async fn send(&mut self, value: &Out) -> Result<(), Failure> {
        self.send_bytes(&serde_json::to_vec(value).map_err(|_| Failure::Protocol)?)
            .await
    }

    pub async fn recv(&mut self) -> Result<In, Failure> {
        if let Some(value) = self.pending.pop_front() {
            return Ok(value);
        }
        serde_json::from_slice(&self.receive_bytes().await?).map_err(|_| Failure::Protocol)
    }
}

impl<Out, In: DeserializeOwned> Channel<Out, In> {
    async fn control(&mut self, frame: Request) -> Result<Response, Failure> {
        {
            let Wire::Relay(socket) = &mut self.wire else {
                return Err(Failure::Protocol);
            };
            timeout(SETUP, relay::send_request(socket, frame))
                .await
                .map_err(|_| Failure::Timeout)??;
        }
        loop {
            let payload = {
                let Wire::Relay(socket) = &mut self.wire else {
                    return Err(Failure::Protocol);
                };
                match relay::read(socket).await? {
                    Response::Data(data) if data.pairing_id == self.pairing_id => {
                        Some(data.payload)
                    }
                    Response::SpliceStatus { pairing_id, online }
                        if pairing_id == self.pairing_id =>
                    {
                        if online {
                            None
                        } else {
                            return Err(Failure::PeerOffline);
                        }
                    }
                    Response::Unpaired { .. } => return Err(Failure::Invitation),
                    other => return Ok(other),
                }
            };
            let Some(payload) = payload else {
                continue;
            };
            let bytes = self.decrypt_payload(&payload)?;
            let value = serde_json::from_slice(&bytes).map_err(|_| Failure::Protocol)?;
            self.pending.push_back(value);
        }
    }

    pub async fn push_request(&mut self) -> Result<bool, Failure> {
        match &self.wire {
            Wire::Relay(_) => {}
            Wire::SharedRelay { relay, .. } => {
                return timeout(SETUP, relay.push_request(&self.pairing_id))
                    .await
                    .map_err(|_| Failure::Timeout)?;
            }
            Wire::Direct { .. } => return Ok(false),
        }
        match self
            .control(Request::PushRequest {
                pairing_id: self.pairing_id.clone(),
            })
            .await?
        {
            Response::PushResult { pairing_id, sent } if pairing_id == self.pairing_id => Ok(sent),
            _ => Err(Failure::Protocol),
        }
    }
}

#[derive(Clone, Copy)]
enum WaiterKind {
    OfferRegistered,
    PushResult,
    Unpaired,
}

impl WaiterKind {
    fn matches(self, expected: Option<&str>, response: &Response) -> bool {
        match (self, response) {
            (
                _,
                Response::Error {
                    pairing_id: got, ..
                },
            ) => match (expected, got.as_deref()) {
                (Some(left), Some(right)) => left == right,
                (None, None) => true,
                _ => false,
            },
            (Self::OfferRegistered, Response::OfferRegistered { pairing_id, .. }) => {
                expected == Some(pairing_id.as_str())
            }
            (Self::PushResult, Response::PushResult { pairing_id, .. }) => {
                expected == Some(pairing_id.as_str())
            }
            (Self::Unpaired, Response::Unpaired { pairing_id }) => {
                expected == Some(pairing_id.as_str())
            }
            _ => false,
        }
    }
}

struct Waiter {
    pairing_id: Option<String>,
    kind: WaiterKind,
    reply: oneshot::Sender<Result<Response, Failure>>,
}

type RouteSender = mpsc::Sender<Result<Response, Failure>>;

struct SharedRelayInner {
    url: String,
    token: String,
    push: bool,
    out: mpsc::Sender<Request>,
    revocations: broadcast::Sender<String>,
    routes: StdMutex<HashMap<String, (u64, RouteSender)>>,
    waiter: StdMutex<Option<Waiter>>,
    control: AsyncMutex<()>,
    alive: AtomicBool,
    next_route: AtomicU64,
}

/// One authenticated host relay socket shared by every pairing on that relay.
#[derive(Clone)]
pub struct SharedRelay {
    inner: Arc<SharedRelayInner>,
}

pub struct RelayRoute {
    relay: SharedRelay,
    pairing_id: String,
    id: u64,
    rx: mpsc::Receiver<Result<Response, Failure>>,
}

impl Drop for RelayRoute {
    fn drop(&mut self) {
        let mut routes = self
            .relay
            .inner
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

impl RelayRoute {
    async fn recv(&mut self) -> Result<Response, Failure> {
        match self.rx.recv().await {
            Some(Ok(response)) => Ok(response),
            Some(Err(error)) => Err(error),
            None => Err(Failure::Transport),
        }
    }
}

impl SharedRelay {
    pub fn url(&self) -> &str {
        &self.inner.url
    }

    pub fn token(&self) -> &str {
        &self.inner.token
    }

    pub fn push_supported(&self) -> bool {
        self.inner.push
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    /// Pairing IDs revoked by the relay on this authenticated host socket, including
    /// pairings that currently have no active route.
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<String> {
        self.inner.revocations.subscribe()
    }

    fn route(&self, pairing_id: &str) -> RelayRoute {
        let (tx, rx) = mpsc::channel(ROUTE_QUEUE_CAPACITY);
        let id = self.inner.next_route.fetch_add(1, Ordering::SeqCst);
        self.inner
            .routes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(pairing_id.to_owned(), (id, tx));
        RelayRoute {
            relay: self.clone(),
            pairing_id: pairing_id.to_owned(),
            id,
            rx,
        }
    }

    async fn send_frame(&self, frame: Request) -> Result<(), Failure> {
        if !self.is_alive() {
            return Err(Failure::Transport);
        }
        timeout(SETUP, self.inner.out.send(frame))
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Transport)
    }

    async fn request(
        &self,
        frame: Request,
        kind: WaiterKind,
        pairing_id: Option<&str>,
    ) -> Result<Response, Failure> {
        let _guard = self.inner.control.lock().await;
        if !self.is_alive() {
            return Err(Failure::Transport);
        }
        let (tx, rx) = oneshot::channel();
        *self
            .inner
            .waiter
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Waiter {
            pairing_id: pairing_id.map(str::to_owned),
            kind,
            reply: tx,
        });
        let sent = timeout(SETUP, self.inner.out.send(frame)).await;
        if !matches!(sent, Ok(Ok(()))) {
            *self
                .inner
                .waiter
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = None;
            return Err(match sent {
                Ok(Err(_)) => Failure::Transport,
                Err(_) => Failure::Timeout,
                Ok(Ok(())) => unreachable!(),
            });
        }
        rx.await.map_err(|_| Failure::Transport)?
    }

    async fn push_request(&self, pairing_id: &str) -> Result<bool, Failure> {
        match self
            .request(
                Request::PushRequest {
                    pairing_id: pairing_id.to_owned(),
                },
                WaiterKind::PushResult,
                Some(pairing_id),
            )
            .await?
        {
            Response::PushResult {
                pairing_id: got,
                sent,
            } if got == pairing_id => Ok(sent),
            _ => Err(Failure::Protocol),
        }
    }

    pub async fn unpair(&self, pairing_id: &str) {
        let _ = self
            .request(
                Request::Unpair {
                    pairing_id: pairing_id.to_owned(),
                },
                WaiterKind::Unpaired,
                Some(pairing_id),
            )
            .await;
    }

    async fn offer_register(&self, offer: &Offer) -> Result<(), Failure> {
        match self
            .request(
                Request::OfferRegister {
                    pairing_id: offer.pairing_id.clone(),
                    code: offer.code.clone(),
                    expires_at: offer.expires_at,
                },
                WaiterKind::OfferRegistered,
                Some(&offer.pairing_id),
            )
            .await?
        {
            Response::OfferRegistered {
                pairing_id,
                expires_at,
            } if pairing_id == offer.pairing_id && expires_at == offer.expires_at => Ok(()),
            _ => Err(Failure::Protocol),
        }
    }
}

fn dispatch_relay_response(inner: &SharedRelayInner, response: Response) {
    if let Response::Unpaired { pairing_id } = &response {
        let _ = inner.revocations.send(pairing_id.clone());
    }
    {
        let mut waiter = inner
            .waiter
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if waiter.as_ref().is_some_and(|waiting| {
            waiting
                .kind
                .matches(waiting.pairing_id.as_deref(), &response)
        }) {
            let waiting = waiter.take().expect("waiter checked above");
            let result = match response {
                Response::Error { error, .. } => Err(failure_for_error(error)),
                other => Ok(other),
            };
            let _ = waiting.reply.send(result);
            return;
        }
    }
    let send = |pairing_id: &str, response: Result<Response, Failure>| {
        let mut routes = inner
            .routes
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some((_, tx)) = routes.get(pairing_id) else {
            return;
        };
        match tx.try_send(response) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                // Never drop one Noise ciphertext and continue the stream: close
                // only the overflowing route so its owner reconnects and resyncs.
                routes.remove(pairing_id);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    };
    match response {
        Response::Data(data) => {
            let pairing_id = data.pairing_id.clone();
            send(&pairing_id, Ok(Response::Data(data)));
        }
        Response::PairHandshake(message) => {
            let pairing_id = message.pairing_id.clone();
            send(&pairing_id, Ok(Response::PairHandshake(message)));
        }
        Response::PairStatus(status) => {
            let pairing_id = status.pairing_id.clone();
            send(&pairing_id, Ok(Response::PairStatus(status)));
        }
        Response::SpliceStatus { pairing_id, online } => {
            let id = pairing_id.clone();
            send(&id, Ok(Response::SpliceStatus { pairing_id, online }));
        }
        Response::Unpaired { pairing_id } => {
            let id = pairing_id.clone();
            send(&id, Ok(Response::Unpaired { pairing_id }));
        }
        Response::Error {
            error,
            pairing_id: Some(pairing_id),
        } => send(&pairing_id, Err(failure_for_error(error))),
        _ => {}
    }
}

async fn run_shared_relay(
    mut socket: Socket,
    weak: Weak<SharedRelayInner>,
    mut out: mpsc::Receiver<Request>,
) {
    let mut failure = Failure::Transport;
    loop {
        tokio::select! {
            outgoing = out.recv() => {
                let Some(frame) = outgoing else { break };
                if let Err(error) = relay::send_request(&mut socket, frame).await {
                    failure = error;
                    break;
                }
            }
            incoming = relay::read_response(&mut socket) => match incoming {
                Ok(response) => match weak.upgrade() {
                    Some(inner) => dispatch_relay_response(&inner, response),
                    None => return,
                },
                Err(error) => {
                    failure = error;
                    break;
                }
            },
        }
    }
    if let Some(inner) = weak.upgrade() {
        inner.alive.store(false, Ordering::SeqCst);
        let mut waiter = inner
            .waiter
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(waiting) = waiter.take() {
            let _ = waiting.reply.send(Err(failure));
        }
        drop(waiter);
        inner
            .routes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}

fn start_shared_relay(url: String, token: String, push: bool, socket: Socket) -> SharedRelay {
    let (out, out_rx) = mpsc::channel(OUTBOUND_QUEUE_CAPACITY);
    let (revocations, _) = broadcast::channel(64);
    let inner = Arc::new(SharedRelayInner {
        url,
        token,
        push,
        out,
        revocations,
        routes: StdMutex::new(HashMap::new()),
        waiter: StdMutex::new(None),
        control: AsyncMutex::new(()),
        alive: AtomicBool::new(true),
        next_route: AtomicU64::new(1),
    });
    let weak = Arc::downgrade(&inner);
    tokio::spawn(async move {
        run_shared_relay(socket, weak, out_rx).await;
    });
    SharedRelay { inner }
}

/// Open (or re-authenticate) a host relay socket that can multiplex multiple pairings.
pub async fn connect_host_relay(
    relay: &str,
    identity: &Identity,
    token: &str,
) -> Result<SharedRelay, Failure> {
    if token.is_empty() {
        return Err(Failure::Invitation);
    }
    identity.validate().map_err(|_| Failure::Invitation)?;
    let relay_url = endpoint::normalize_relay(relay).map_err(|_| Failure::Address)?;
    let auth = authenticate(&relay_url, identity, Role::Host, Some(token), "Peno host").await?;
    Ok(start_shared_relay(
        relay_url,
        auth.token,
        auth.push,
        auth.socket,
    ))
}

struct Auth {
    socket: Socket,
    token: String,
    push: bool,
}

pub(crate) async fn register(
    socket: &mut Socket,
    identity: &Identity,
    role: Role,
    name: &str,
) -> Result<(String, bool), Failure> {
    let hello = Hello::Register {
        role,
        device_id: identity.device_id.clone(),
        public_key: identity.public_key.clone(),
        name: Some(name.into()),
    };
    timeout(SETUP, relay::send_request(socket, Request::Hello(hello)))
        .await
        .map_err(|_| Failure::Timeout)??;
    let response = timeout(SETUP, relay::read(socket))
        .await
        .map_err(|_| Failure::Timeout)??;
    match response {
        Response::Welcome {
            device_id,
            role: actual,
            push,
            token: Some(token),
        } if device_id == identity.device_id && actual == role && !token.is_empty() => {
            Ok((token, push))
        }
        _ => Err(Failure::Protocol),
    }
}

pub(crate) async fn reconnect(
    socket: &mut Socket,
    identity: &Identity,
    role: Role,
    token: &str,
) -> Result<bool, Failure> {
    let hello = Hello::Reconnect {
        device_id: identity.device_id.clone(),
        token: token.into(),
    };
    timeout(SETUP, relay::send_request(socket, Request::Hello(hello)))
        .await
        .map_err(|_| Failure::Timeout)??;
    let response = timeout(SETUP, relay::read(socket))
        .await
        .map_err(|_| Failure::Timeout)??;
    match response {
        Response::Welcome {
            device_id,
            role: actual,
            push,
            token: None,
        } if device_id == identity.device_id && actual == role => Ok(push),
        _ => Err(Failure::Protocol),
    }
}

async fn authenticate(
    relay_url: &str,
    identity: &Identity,
    role: Role,
    token: Option<&str>,
    name: &str,
) -> Result<Auth, Failure> {
    identity.validate().map_err(|_| Failure::Invitation)?;
    let mut socket = timeout(SETUP, relay::connect(relay_url))
        .await
        .map_err(|_| Failure::Timeout)??;
    let (token, push) = match token {
        Some(token) if !token.is_empty() => {
            let push = reconnect(&mut socket, identity, role, token).await?;
            (token.to_owned(), push)
        }
        _ => register(&mut socket, identity, role, name).await?,
    };
    Ok(Auth {
        socket,
        token,
        push,
    })
}

/// Ensure this host identity has a relay bearer token without starting pairing.
/// A stale token retries registration on a fresh socket; a `device_conflict` on
/// registration (for example after local state loss on the hosted relay) rotates
/// the host identity so `identity` and persisted state stay consistent. Existing
/// pairings on a rotated identity must be re-paired.
pub async fn ensure_relay_token(
    relay: &str,
    identity: &mut Identity,
    token: Option<&str>,
) -> Result<String, Failure> {
    identity.validate().map_err(|_| Failure::Invitation)?;
    let relay_url = endpoint::normalize_relay(relay).map_err(|_| Failure::Address)?;
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        match authenticate(&relay_url, identity, Role::Host, Some(token), "Peno host").await {
            Ok(auth) => return Ok(auth.token),
            Err(Failure::Invitation | Failure::Rejected) => {}
            Err(error) => return Err(error),
        }
    }
    match authenticate(&relay_url, identity, Role::Host, None, "Peno host").await {
        Ok(auth) => Ok(auth.token),
        Err(Failure::Rejected) => {
            let rotated = Identity::generate().map_err(|_| Failure::Transport)?;
            let auth = authenticate(&relay_url, &rotated, Role::Host, None, "Peno host").await?;
            *identity = rotated;
            Ok(auth.token)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn noise_state(
    local_private: &str,
    peer_public: &str,
    secret: &str,
    prologue: &str,
    initiator: bool,
) -> Result<HandshakeState, Failure> {
    let private = link::decode_key(local_private).ok_or(Failure::Invitation)?;
    let remote = link::decode_key(peer_public).ok_or(Failure::Invitation)?;
    let psk = link::decode_key(secret).ok_or(Failure::Invitation)?;
    let builder = Builder::new(NOISE_PARAMS.parse().map_err(|_| Failure::Protocol)?)
        .local_private_key(&private)
        .and_then(|b| b.remote_public_key(&remote))
        .and_then(|b| b.psk(0, &psk))
        .and_then(|b| b.prologue(prologue.as_bytes()))
        .map_err(|_| Failure::Protocol)?;
    if initiator {
        builder.build_initiator().map_err(|_| Failure::Protocol)
    } else {
        builder.build_responder().map_err(|_| Failure::Protocol)
    }
}

pub(crate) async fn handshake(
    socket: &mut Socket,
    pairing_id: &str,
    noise: &mut HandshakeState,
) -> Result<(), Failure> {
    let mut buf = [0; 256];
    while !noise.is_handshake_finished() {
        if noise.is_my_turn() {
            let n = noise
                .write_message(&[], &mut buf)
                .map_err(|_| Failure::Mismatch)?;
            relay::send_request(
                socket,
                Request::PairHandshake(PairHandshake {
                    pairing_id: pairing_id.into(),
                    payload: encode_payload(&buf[..n]),
                }),
            )
            .await?;
        } else {
            match relay::read(socket).await? {
                Response::PairHandshake(msg) if msg.pairing_id == pairing_id => {
                    let raw = decode_payload(&msg.payload).ok_or(Failure::Protocol)?;
                    if !handshake_size_valid(raw.len()) {
                        return Err(Failure::Mismatch);
                    }
                    if noise
                        .read_message(&raw, &mut buf)
                        .map_err(|_| Failure::Mismatch)?
                        != 0
                    {
                        return Err(Failure::Protocol);
                    }
                }
                Response::PairHandshake(_) => return Err(Failure::Mismatch),
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
            }
        }
    }
    Ok(())
}

async fn direct_handshake(
    conn: &mut Connection,
    noise: &mut HandshakeState,
    role: Role,
) -> Result<(), Failure> {
    let mut buf = [0; 256];
    while !noise.is_handshake_finished() {
        if noise.is_my_turn() {
            let n = noise
                .write_message(&[], &mut buf)
                .map_err(|_| Failure::Mismatch)?;
            let payload = encode_payload(&buf[..n]);
            match role {
                Role::Host => {
                    conn.send_host(DirectHostFrame::Handshake { payload })
                        .await?;
                }
                Role::Mobile => {
                    conn.send_client(DirectClientFrame::Handshake { payload })
                        .await?;
                }
            }
        } else {
            let payload = match role {
                Role::Host => match conn.recv_client().await? {
                    DirectClientFrame::Handshake { payload } => payload,
                    _ => return Err(Failure::Protocol),
                },
                Role::Mobile => match conn.recv_host().await? {
                    DirectHostFrame::Handshake { payload } => payload,
                    _ => return Err(Failure::Protocol),
                },
            };
            let raw = decode_payload(&payload).ok_or(Failure::Protocol)?;
            if !handshake_size_valid(raw.len()) {
                return Err(Failure::Mismatch);
            }
            if noise
                .read_message(&raw, &mut buf)
                .map_err(|_| Failure::Mismatch)?
                != 0
            {
                return Err(Failure::Protocol);
            }
        }
    }
    Ok(())
}

pub(crate) async fn wait_pending(
    socket: &mut Socket,
    pairing_id: &str,
) -> Result<Pairing, Failure> {
    match relay::read(socket).await? {
        Response::PairStatus(p) if p.pairing_id == pairing_id => {
            if p.confirmed || !matches!(p.state, PairState::Pending { .. }) {
                return Err(Failure::Protocol);
            }
            if !link::valid_id(&p.peer_id) || link::decode_key(&p.public_key).is_none() {
                return Err(Failure::Protocol);
            }
            Ok(p)
        }
        Response::Unpaired { .. } => Err(Failure::Invitation),
        _ => Err(Failure::Protocol),
    }
}

pub(crate) async fn confirm_pair(
    socket: &mut Socket,
    pairing_id: &str,
    mut approval: oneshot::Receiver<()>,
) -> Result<(), Failure> {
    let mut confirmed = false;
    loop {
        tokio::select! {
            approved = &mut approval, if !confirmed => {
                approved.map_err(|_| Failure::Cancelled)?;
                confirmed = true;
                relay::send_request(socket, Request::PairConfirm { pairing_id: pairing_id.into() }).await?;
            }
            result = relay::read(socket) => match result? {
                Response::PairStatus(p) if p.pairing_id == pairing_id => {
                    if matches!(p.state, PairState::Active {}) {
                        return if confirmed && p.confirmed { Ok(()) } else { Err(Failure::Mismatch) };
                    }
                }
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
            }
        }
    }
}

pub(crate) async fn splice(socket: &mut Socket, pairing_id: &str) -> Result<(), Failure> {
    relay::send_request(
        socket,
        Request::Splice {
            pairing_id: pairing_id.into(),
        },
    )
    .await?;
    loop {
        match relay::read(socket).await? {
            Response::SpliceStatus {
                pairing_id: id,
                online,
            } if id == pairing_id => {
                if online {
                    return Ok(());
                }
            }
            Response::Unpaired { .. } => return Err(Failure::Invitation),
            _ => return Err(Failure::Protocol),
        }
    }
}

async fn finish_channel<Out, In>(
    wire: Wire,
    pairing_id: String,
    noise: HandshakeState,
    push_supported: bool,
    direct_url: Option<String>,
) -> Result<Channel<Out, In>, Failure> {
    let cipher = noise.into_transport_mode().map_err(|_| Failure::Mismatch)?;
    let mut link: Channel<Out, In> =
        Channel::from_parts(wire, pairing_id, cipher, push_supported, direct_url);
    link.send_bytes(READY).await?;
    if link.receive_bytes().await? != READY {
        return Err(Failure::Mismatch);
    }
    Ok(link)
}

async fn reject_wire(wire: Wire, pairing_id: String, noise: HandshakeState) -> Failure {
    let Ok(cipher) = noise.into_transport_mode() else {
        return Failure::Mismatch;
    };
    let mut link = Channel::<(), ()>::from_parts(wire, pairing_id, cipher, false, None);
    let _ = link.send_bytes(REJECT).await;
    link.close().await;
    Failure::Cancelled
}

pub(crate) async fn finish_transport<Out, In>(
    socket: Socket,
    pairing_id: String,
    noise: HandshakeState,
    push_supported: bool,
) -> Result<Channel<Out, In>, Failure> {
    finish_channel(Wire::Relay(socket), pairing_id, noise, push_supported, None).await
}

pub(crate) fn now_secs() -> Result<i64, Failure> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::Protocol)?
        .as_secs();
    i64::try_from(seconds).map_err(|_| Failure::Protocol)
}

pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N], Failure> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Failure::Protocol)?;
    Ok(bytes)
}

pub(crate) fn random_id() -> Result<String, Failure> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<16>()?))
}

pub(crate) fn random_code() -> Result<String, Failure> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<24>()?))
}

fn invite_failure(error: InviteError) -> Failure {
    match error {
        InviteError::Address => Failure::Address,
        _ => Failure::Invitation,
    }
}

async fn finish_shared_channel<Out, In>(
    relay: SharedRelay,
    route: RelayRoute,
    pairing_id: String,
    noise: HandshakeState,
) -> Result<Channel<Out, In>, Failure> {
    let cipher = noise.into_transport_mode().map_err(|_| Failure::Mismatch)?;
    let push = relay.push_supported();
    let mut link: Channel<Out, In> = Channel::from_parts(
        Wire::SharedRelay { relay, route },
        pairing_id,
        cipher,
        push,
        None,
    );
    link.send_bytes(READY).await?;
    if link.receive_bytes().await? != READY {
        return Err(Failure::Mismatch);
    }
    Ok(link)
}

async fn shared_wait_pending(route: &mut RelayRoute, pairing_id: &str) -> Result<Pairing, Failure> {
    match route.recv().await? {
        Response::PairStatus(p) if p.pairing_id == pairing_id => {
            if p.confirmed || !matches!(p.state, PairState::Pending { .. }) {
                return Err(Failure::Protocol);
            }
            if !link::valid_id(&p.peer_id) || link::decode_key(&p.public_key).is_none() {
                return Err(Failure::Protocol);
            }
            Ok(p)
        }
        Response::Unpaired { .. } => Err(Failure::Invitation),
        _ => Err(Failure::Protocol),
    }
}

async fn shared_handshake(
    relay: &SharedRelay,
    route: &mut RelayRoute,
    pairing_id: &str,
    noise: &mut HandshakeState,
) -> Result<(), Failure> {
    let mut buf = [0; 256];
    while !noise.is_handshake_finished() {
        if noise.is_my_turn() {
            let n = noise
                .write_message(&[], &mut buf)
                .map_err(|_| Failure::Mismatch)?;
            relay
                .send_frame(Request::PairHandshake(PairHandshake {
                    pairing_id: pairing_id.into(),
                    payload: encode_payload(&buf[..n]),
                }))
                .await?;
        } else {
            match route.recv().await? {
                Response::PairHandshake(msg) if msg.pairing_id == pairing_id => {
                    let raw = decode_payload(&msg.payload).ok_or(Failure::Protocol)?;
                    if !handshake_size_valid(raw.len()) {
                        return Err(Failure::Mismatch);
                    }
                    if noise
                        .read_message(&raw, &mut buf)
                        .map_err(|_| Failure::Mismatch)?
                        != 0
                    {
                        return Err(Failure::Protocol);
                    }
                }
                Response::PairHandshake(_) => return Err(Failure::Mismatch),
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
            }
        }
    }
    Ok(())
}

async fn shared_confirm_pair(
    route: &mut RelayRoute,
    relay: &SharedRelay,
    pairing_id: &str,
    mut approval: oneshot::Receiver<()>,
) -> Result<(), Failure> {
    let mut confirmed = false;
    loop {
        tokio::select! {
            approved = &mut approval, if !confirmed => {
                approved.map_err(|_| Failure::Cancelled)?;
                confirmed = true;
                relay
                    .send_frame(Request::PairConfirm {
                        pairing_id: pairing_id.into(),
                    })
                    .await?;
            }
            result = route.recv() => match result? {
                Response::PairStatus(p) if p.pairing_id == pairing_id => {
                    if matches!(p.state, PairState::Active {}) {
                        return if confirmed && p.confirmed { Ok(()) } else { Err(Failure::Mismatch) };
                    }
                }
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
            }
        }
    }
}

async fn shared_splice(
    route: &mut RelayRoute,
    relay: &SharedRelay,
    pairing_id: &str,
) -> Result<(), Failure> {
    relay
        .send_frame(Request::Splice {
            pairing_id: pairing_id.into(),
        })
        .await?;
    loop {
        match route.recv().await? {
            Response::SpliceStatus {
                pairing_id: id,
                online,
            } if id == pairing_id => {
                if online {
                    return Ok(());
                }
            }
            Response::Unpaired { .. } => return Err(Failure::Invitation),
            _ => return Err(Failure::Protocol),
        }
    }
}

async fn shared_run_relay_pair_steps(
    relay: &SharedRelay,
    route: &mut RelayRoute,
    identity: &Identity,
    offer: &Offer,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(HandshakeState, String, String), Failure> {
    let pending = timeout(PAIR, shared_wait_pending(route, &offer.pairing_id))
        .await
        .map_err(|_| Failure::Timeout)??;
    let context = prologue(
        Transport::Relay,
        &identity.device_id,
        &pending.peer_id,
        &offer.pairing_id,
    );
    let mut noise = noise_state(
        &identity.private_key,
        &pending.public_key,
        &offer.secret,
        &context,
        false,
    )?;
    timeout(
        SETUP,
        shared_handshake(relay, route, &offer.pairing_id, &mut noise),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    let code = sas(noise.get_handshake_hash()).ok_or(Failure::Protocol)?;
    let (tx, rx) = oneshot::channel();
    verify(code, tx);
    timeout(
        PAIR,
        shared_confirm_pair(route, relay, &offer.pairing_id, rx),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    timeout(SETUP, shared_splice(route, relay, &offer.pairing_id))
        .await
        .map_err(|_| Failure::Timeout)??;
    Ok((noise, pending.peer_id, pending.public_key))
}

/// Pair one phone over a shared host relay connection; concurrent pairings
/// keep using the same authenticated socket.
#[allow(clippy::too_many_arguments)]
pub async fn host_pair_relay_shared(
    relay: &SharedRelay,
    identity: &Identity,
    offer: &Offer,
    direct: &[String],
    publish: impl FnOnce(String),
    verify: impl FnOnce(String, oneshot::Sender<()>),
    mut cancel: oneshot::Receiver<()>,
) -> Result<(Host, Credentials), Failure> {
    identity.validate().map_err(|_| Failure::Invitation)?;
    let relay_url = endpoint::normalize_relay(relay.url()).map_err(|_| Failure::Address)?;
    let mut route = relay.route(&offer.pairing_id);
    timeout(SETUP, relay.offer_register(offer))
        .await
        .map_err(|_| Failure::Timeout)??;
    let invite = Invite {
        host: identity.device_id.clone(),
        key: identity.public_key.clone(),
        pairing: offer.pairing_id.clone(),
        code: offer.code.clone(),
        secret: offer.secret.clone(),
        relay: Some(relay_url.clone()),
        direct: direct.to_vec(),
    };
    publish(invite::encode(&invite).map_err(invite_failure)?);
    let outcome = {
        let steps = shared_run_relay_pair_steps(relay, &mut route, identity, offer, verify);
        tokio::pin!(steps);
        tokio::select! {
            _ = &mut cancel => None,
            result = &mut steps => Some(result),
        }
    };
    let (noise, peer_id, peer_key) = match outcome {
        Some(result) => result?,
        None => {
            let _ = relay
                .send_frame(Request::Unpair {
                    pairing_id: offer.pairing_id.clone(),
                })
                .await;
            return Err(Failure::Cancelled);
        }
    };
    let host = timeout(
        SETUP,
        finish_shared_channel::<app::Update, app::HostFrame>(
            relay.clone(),
            route,
            offer.pairing_id.clone(),
            noise,
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    let credentials = Credentials {
        url: relay_url,
        device_id: identity.device_id.clone(),
        token: relay.token().to_owned(),
        private_key: identity.private_key.clone(),
        public_key: identity.public_key.clone(),
        pairing_id: offer.pairing_id.clone(),
        peer_id,
        peer_key,
        secret: offer.secret.clone(),
        direct: direct.to_vec(),
        last_direct: None,
    };
    Ok((host, credentials))
}

pub async fn host_resume_shared(
    relay: &SharedRelay,
    credentials: &Credentials,
) -> Result<Host, Failure> {
    if credentials.url.is_empty() || credentials.token.is_empty() {
        return Err(Failure::Address);
    }
    let identity = credential_identity(credentials)?;
    identity.validate().map_err(|_| Failure::Invitation)?;
    let mut route = relay.route(&credentials.pairing_id);
    let context = prologue(
        Transport::Relay,
        &credentials.device_id,
        &credentials.peer_id,
        &credentials.pairing_id,
    );
    let mut noise = noise_state(
        &credentials.private_key,
        &credentials.peer_key,
        &credentials.secret,
        &context,
        false,
    )?;
    timeout(RESUME, async {
        shared_splice(&mut route, relay, &credentials.pairing_id).await?;
        shared_handshake(relay, &mut route, &credentials.pairing_id, &mut noise).await
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    timeout(
        SETUP,
        finish_shared_channel::<app::Update, app::HostFrame>(
            relay.clone(),
            route,
            credentials.pairing_id.clone(),
            noise,
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)?
}

pub async fn host_push_shared(relay: &SharedRelay, pairing_id: &str) -> Result<bool, Failure> {
    timeout(SETUP, relay.push_request(pairing_id))
        .await
        .map_err(|_| Failure::Timeout)?
}

/// Host direct handshake after the listener has validated hello and claim.
pub struct DirectResponder {
    conn: Connection,
    pairing_id: String,
    noise: HandshakeState,
}

impl DirectResponder {
    pub fn sas(&self) -> Option<String> {
        sas(self.noise.get_handshake_hash())
    }

    pub async fn finish(self, approved: bool) -> Result<Host, Failure> {
        let wire = Wire::Direct {
            conn: self.conn,
            role: Role::Host,
        };
        if !approved {
            return Err(reject_wire(wire, self.pairing_id, self.noise).await);
        }
        timeout(
            SETUP,
            finish_channel::<app::Update, app::HostFrame>(
                wire,
                self.pairing_id,
                self.noise,
                false,
                None,
            ),
        )
        .await
        .map_err(|_| Failure::Timeout)?
    }
}

pub async fn direct_server_handshake(
    mut conn: Connection,
    identity: &Identity,
    pairing_id: &str,
    peer_id: &str,
    peer_key: &str,
    secret: &str,
) -> Result<DirectResponder, Failure> {
    let context = prologue(Transport::Direct, &identity.device_id, peer_id, pairing_id);
    let mut noise = noise_state(&identity.private_key, peer_key, secret, &context, false)?;
    direct_handshake(&mut conn, &mut noise, Role::Host).await?;
    Ok(DirectResponder {
        conn,
        pairing_id: pairing_id.to_owned(),
        noise,
    })
}

struct PreparedPhonePair {
    conn: Connection,
    noise: HandshakeState,
    sas: String,
    url: String,
    credentials: Credentials,
}

async fn prepare_direct_pair(
    url: &str,
    invite: &Invite,
    identity: &Identity,
) -> Result<PreparedPhonePair, Failure> {
    let mut conn = Connection::connect(url).await?;
    conn.send_client(DirectClientFrame::Hello {
        host_id: invite.host.clone(),
        pairing_id: invite.pairing.clone(),
        mode: DirectMode::Pair,
    })
    .await?;
    match conn.recv_host().await? {
        DirectHostFrame::Hello {
            host_id,
            pairing_id,
            mode,
        } if host_id == invite.host && pairing_id == invite.pairing && mode == DirectMode::Pair => {
        }
        _ => return Err(Failure::Protocol),
    }
    conn.send_client(DirectClientFrame::PairClaim {
        code: invite.code.clone(),
        phone_id: identity.device_id.clone(),
        public_key: identity.public_key.clone(),
    })
    .await?;
    let context = prologue(
        Transport::Direct,
        &invite.host,
        &identity.device_id,
        &invite.pairing,
    );
    let mut noise = noise_state(
        &identity.private_key,
        &invite.key,
        &invite.secret,
        &context,
        true,
    )?;
    direct_handshake(&mut conn, &mut noise, Role::Mobile).await?;
    let code = sas(noise.get_handshake_hash()).ok_or(Failure::Protocol)?;
    let mut direct = vec![url.to_owned()];
    for candidate in &invite.direct {
        if candidate != url && !direct.contains(candidate) {
            direct.push(candidate.clone());
        }
    }
    let credentials = Credentials {
        url: String::new(),
        device_id: identity.device_id.clone(),
        token: String::new(),
        private_key: identity.private_key.clone(),
        public_key: identity.public_key.clone(),
        pairing_id: invite.pairing.clone(),
        peer_id: invite.host.clone(),
        peer_key: invite.key.clone(),
        secret: invite.secret.clone(),
        direct,
        last_direct: Some(url.to_owned()),
    };
    Ok(PreparedPhonePair {
        conn,
        noise,
        sas: code,
        url: url.to_owned(),
        credentials,
    })
}

async fn prepare_direct_pair_candidates(
    invite: &Invite,
    identity: &Identity,
) -> Result<PreparedPhonePair, Failure> {
    let mut urls = invite.direct.clone();
    if urls.is_empty() {
        return Err(Failure::Address);
    }
    let discovery = discovery::discover_urls(&invite.host, DIRECT_DISCOVER);
    tokio::pin!(discovery);
    let mut discovery_polled = false;
    let deadline = tokio::time::Instant::now() + DIRECT_TOTAL;
    let mut index = 0;
    let mut last = Failure::Transport;
    loop {
        if index < urls.len() {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            let url = urls[index].clone();
            index += 1;
            let attempt = timeout(
                remaining.min(DIRECT_ATTEMPT),
                prepare_direct_pair(&url, invite, identity),
            );
            match attempt.await {
                Ok(Ok(prepared)) => return Ok(prepared),
                Ok(Err(error)) => last = error,
                Err(_) => last = Failure::Timeout,
            }
            continue;
        }
        if !discovery_polled {
            discovery_polled = true;
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining > Duration::from_millis(20)
                && let Ok(found) = timeout(remaining, &mut discovery).await
            {
                let before = urls.len();
                for url in found {
                    if !urls.contains(&url) {
                        urls.push(url);
                    }
                }
                if urls.len() != before {
                    continue;
                }
            }
        }
        break;
    }
    Err(last)
}

async fn finish_direct_phone_pair(
    prepared: PreparedPhonePair,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Phone, Credentials), Failure> {
    let (tx, rx) = oneshot::channel();
    verify(prepared.sas, tx);
    let approved = timeout(PAIR, rx)
        .await
        .map_err(|_| Failure::Timeout)?
        .is_ok();
    let wire = Wire::Direct {
        conn: prepared.conn,
        role: Role::Mobile,
    };
    if !approved {
        return Err(reject_wire(wire, prepared.credentials.pairing_id, prepared.noise).await);
    }
    let phone = timeout(
        SETUP,
        finish_channel::<app::Query, app::Update>(
            wire,
            prepared.credentials.pairing_id.clone(),
            prepared.noise,
            false,
            Some(prepared.url),
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    Ok((phone, prepared.credentials))
}

async fn phone_pair_relay(
    invite: &Invite,
    relay: &str,
    identity: &Identity,
    token: Option<&str>,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Phone, Credentials), Failure> {
    let relay_url = endpoint::normalize_relay(relay).map_err(|_| Failure::Address)?;
    let mut auth = authenticate(&relay_url, identity, Role::Mobile, token, "Peno phone").await?;
    timeout(
        SETUP,
        relay::send_request(
            &mut auth.socket,
            Request::PairClaim {
                code: invite.code.clone(),
            },
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    let pending = timeout(SETUP, wait_pending(&mut auth.socket, &invite.pairing))
        .await
        .map_err(|_| Failure::Timeout)??;
    if pending.peer_id != invite.host || pending.public_key != invite.key {
        return Err(Failure::Mismatch);
    }
    let context = prologue(
        Transport::Relay,
        &invite.host,
        &identity.device_id,
        &invite.pairing,
    );
    let mut noise = noise_state(
        &identity.private_key,
        &invite.key,
        &invite.secret,
        &context,
        true,
    )?;
    timeout(
        SETUP,
        handshake(&mut auth.socket, &invite.pairing, &mut noise),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    let code = sas(noise.get_handshake_hash()).ok_or(Failure::Protocol)?;
    let (tx, rx) = oneshot::channel();
    verify(code, tx);
    timeout(PAIR, confirm_pair(&mut auth.socket, &invite.pairing, rx))
        .await
        .map_err(|_| Failure::Timeout)??;
    timeout(SETUP, splice(&mut auth.socket, &invite.pairing))
        .await
        .map_err(|_| Failure::Timeout)??;
    let phone = timeout(
        SETUP,
        finish_transport::<app::Query, app::Update>(
            auth.socket,
            invite.pairing.clone(),
            noise,
            auth.push,
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)??;
    let credentials = Credentials {
        url: relay_url,
        device_id: identity.device_id.clone(),
        token: auth.token,
        private_key: identity.private_key.clone(),
        public_key: identity.public_key.clone(),
        pairing_id: invite.pairing.clone(),
        peer_id: invite.host.clone(),
        peer_key: invite.key.clone(),
        secret: invite.secret.clone(),
        direct: invite.direct.clone(),
        last_direct: None,
    };
    Ok((phone, credentials))
}

/// First pairing on the phone side. `verify` must confirm the SAS before granting access.
pub async fn phone_pair(
    raw_invitation: &str,
    identity: &Identity,
    token: Option<&str>,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Phone, Credentials), Failure> {
    identity.validate().map_err(|_| Failure::Invitation)?;
    let invite = invite::parse(raw_invitation).map_err(invite_failure)?;
    let direct_error = if invite.direct.is_empty() {
        None
    } else {
        match prepare_direct_pair_candidates(&invite, identity).await {
            Ok(prepared) => return finish_direct_phone_pair(prepared, verify).await,
            Err(error) => Some(error),
        }
    };
    match invite.relay.as_deref() {
        Some(relay) => phone_pair_relay(&invite, relay, identity, token, verify).await,
        None => Err(direct_error.unwrap_or(Failure::Address)),
    }
}

fn credential_identity(credentials: &Credentials) -> Result<Identity, Failure> {
    let has_relay = !credentials.url.is_empty() || !credentials.token.is_empty();
    if has_relay && (credentials.url.is_empty() || credentials.token.is_empty()) {
        return Err(Failure::Invitation);
    }
    if !has_relay && credentials.direct.is_empty() && credentials.last_direct.is_none() {
        return Err(Failure::Invitation);
    }
    if !link::valid_id(&credentials.device_id)
        || !link::valid_id(&credentials.peer_id)
        || !link::valid_id(&credentials.pairing_id)
        || link::decode_key(&credentials.peer_key).is_none()
        || link::decode_key(&credentials.secret).is_none()
    {
        return Err(Failure::Invitation);
    }
    let identity = Identity {
        device_id: credentials.device_id.clone(),
        public_key: credentials.public_key.clone(),
        private_key: credentials.private_key.clone(),
    };
    identity.validate().map_err(|_| Failure::Invitation)?;
    Ok(identity)
}

pub async fn phone_resume(credentials: &Credentials) -> Result<Phone, Failure> {
    let identity = credential_identity(credentials)?;
    let has_direct = credentials.last_direct.is_some() || !credentials.direct.is_empty();
    let direct_error = if has_direct {
        match prepare_direct_resume_candidates(credentials, &identity).await {
            Ok(phone) => return Ok(phone),
            Err(error) => Some(error),
        }
    } else {
        None
    };
    if !credentials.url.is_empty() && !credentials.token.is_empty() {
        return phone_resume_relay(credentials, &identity).await;
    }
    Err(direct_error.unwrap_or(Failure::Address))
}

fn direct_candidates(credentials: &Credentials) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(last) = &credentials.last_direct {
        urls.push(last.clone());
    }
    for url in &credentials.direct {
        if !urls.contains(url) {
            urls.push(url.clone());
        }
    }
    urls
}

async fn prepare_direct_resume(url: &str, credentials: &Credentials) -> Result<Phone, Failure> {
    let mut conn = Connection::connect(url).await?;
    conn.send_client(DirectClientFrame::Hello {
        host_id: credentials.peer_id.clone(),
        pairing_id: credentials.pairing_id.clone(),
        mode: DirectMode::Resume,
    })
    .await?;
    match conn.recv_host().await? {
        DirectHostFrame::Hello {
            host_id,
            pairing_id,
            mode,
        } if host_id == credentials.peer_id
            && pairing_id == credentials.pairing_id
            && mode == DirectMode::Resume => {}
        _ => return Err(Failure::Protocol),
    }
    let context = prologue(
        Transport::Direct,
        &credentials.peer_id,
        &credentials.device_id,
        &credentials.pairing_id,
    );
    let mut noise = noise_state(
        &credentials.private_key,
        &credentials.peer_key,
        &credentials.secret,
        &context,
        true,
    )?;
    direct_handshake(&mut conn, &mut noise, Role::Mobile).await?;
    timeout(
        SETUP,
        finish_channel::<app::Query, app::Update>(
            Wire::Direct {
                conn,
                role: Role::Mobile,
            },
            credentials.pairing_id.clone(),
            noise,
            false,
            Some(url.to_owned()),
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)?
}

async fn prepare_direct_resume_candidates(
    credentials: &Credentials,
    _identity: &Identity,
) -> Result<Phone, Failure> {
    let mut urls = direct_candidates(credentials);
    if urls.is_empty() {
        return Err(Failure::Address);
    }
    let discovery = discovery::discover_urls(&credentials.peer_id, DIRECT_DISCOVER);
    tokio::pin!(discovery);
    let mut discovery_polled = false;
    let deadline = tokio::time::Instant::now() + DIRECT_TOTAL;
    let mut index = 0;
    let mut last = Failure::Transport;
    loop {
        if index < urls.len() {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            let url = urls[index].clone();
            index += 1;
            let attempt = timeout(
                remaining.min(DIRECT_ATTEMPT),
                prepare_direct_resume(&url, credentials),
            );
            match attempt.await {
                Ok(Ok(phone)) => return Ok(phone),
                Ok(Err(error)) => last = error,
                Err(_) => last = Failure::Timeout,
            }
            continue;
        }
        if !discovery_polled {
            discovery_polled = true;
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining > Duration::from_millis(20)
                && let Ok(found) = timeout(remaining, &mut discovery).await
            {
                let before = urls.len();
                for url in found {
                    if !urls.contains(&url) {
                        urls.push(url);
                    }
                }
                if urls.len() != before {
                    continue;
                }
            }
        }
        break;
    }
    Err(last)
}

async fn phone_resume_relay(
    credentials: &Credentials,
    identity: &Identity,
) -> Result<Phone, Failure> {
    let relay_url = endpoint::normalize_relay(&credentials.url).map_err(|_| Failure::Address)?;
    let mut auth = authenticate(
        &relay_url,
        identity,
        Role::Mobile,
        Some(&credentials.token),
        "Peno phone",
    )
    .await?;
    let context = prologue(
        Transport::Relay,
        &credentials.peer_id,
        &credentials.device_id,
        &credentials.pairing_id,
    );
    let mut noise = noise_state(
        &credentials.private_key,
        &credentials.peer_key,
        &credentials.secret,
        &context,
        true,
    )?;
    timeout(RESUME, async {
        splice(&mut auth.socket, &credentials.pairing_id).await?;
        handshake(&mut auth.socket, &credentials.pairing_id, &mut noise).await
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    timeout(
        SETUP,
        finish_channel(
            Wire::Relay(auth.socket),
            credentials.pairing_id.clone(),
            noise,
            auth.push,
            None,
        ),
    )
    .await
    .map_err(|_| Failure::Timeout)?
}

pub async fn unpair(credentials: &Credentials, role: Role) -> Result<(), Failure> {
    let identity = credential_identity(credentials)?;
    if credentials.url.is_empty() || credentials.token.is_empty() {
        return Ok(());
    }
    let relay_url = endpoint::normalize_relay(&credentials.url).map_err(|_| Failure::Address)?;
    let mut auth = authenticate(
        &relay_url,
        &identity,
        role,
        Some(&credentials.token),
        "Peno link",
    )
    .await?;
    timeout(SETUP, async {
        relay::send_request(
            &mut auth.socket,
            Request::Unpair {
                pairing_id: credentials.pairing_id.clone(),
            },
        )
        .await?;
        match relay::read(&mut auth.socket).await? {
            Response::Unpaired { pairing_id } if pairing_id == credentials.pairing_id => Ok(()),
            _ => Err(Failure::Protocol),
        }
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn shared_relay_route_overflow_closes_route_instead_of_growing_unbounded() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            std::future::pending::<()>().await;
        });
        let socket = relay::connect(&url).await.unwrap();
        let relay = start_shared_relay(url, "token".into(), false, socket);
        let mut route = relay.route("pair_1");
        for i in 0..10_000 {
            dispatch_relay_response(
                &relay.inner,
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: format!("payload-{i}"),
                    droppable: None,
                }),
            );
        }
        let overflow_result = tokio::time::timeout(Duration::from_millis(500), async {
            let mut received = 0usize;
            loop {
                match route.recv().await {
                    Ok(_) => {
                        received += 1;
                        assert!(
                            received <= 1024,
                            "route queue is unbounded: delivered {received} frames"
                        );
                    }
                    Err(error) => return (received, error),
                }
            }
        })
        .await
        .expect("overflowed route must terminate instead of hanging");
        assert!(matches!(overflow_result.1, Failure::Transport));
        server.abort();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn shared_relay_outbound_and_routes_are_bounded_and_isolated() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            std::future::pending::<()>().await;
        });
        let socket = relay::connect(&url).await.unwrap();
        let relay = start_shared_relay(url, "token".into(), false, socket);
        assert_eq!(relay.inner.out.max_capacity(), OUTBOUND_QUEUE_CAPACITY);
        let mut overflowed = relay.route("pair_1");
        let mut healthy = relay.route("pair_2");
        assert_eq!(overflowed.rx.max_capacity(), ROUTE_QUEUE_CAPACITY);
        for _ in 0..(ROUTE_QUEUE_CAPACITY * 4) {
            dispatch_relay_response(
                &relay.inner,
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: "aGVsbG8".into(),
                    droppable: None,
                }),
            );
        }
        assert!(relay.is_alive());
        dispatch_relay_response(
            &relay.inner,
            Response::Data(Data {
                pairing_id: "pair_2".into(),
                payload: "c2Vjb25k".into(),
                droppable: None,
            }),
        );
        match tokio::time::timeout(Duration::from_secs(1), healthy.recv())
            .await
            .unwrap()
            .unwrap()
        {
            Response::Data(data) => assert_eq!(data.payload, "c2Vjb25k"),
            other => panic!("unexpected response: {other:?}"),
        }
        let drained = tokio::time::timeout(Duration::from_secs(1), async {
            let mut count = 0;
            loop {
                match overflowed.recv().await {
                    Ok(_) => count += 1,
                    Err(error) => return (count, error),
                }
            }
        })
        .await
        .unwrap();
        assert!(drained.0 <= ROUTE_QUEUE_CAPACITY);
        assert_eq!(drained.1, Failure::Transport);
        server.abort();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn shared_route_droppable_data_still_decrypts_in_order() {
        let (sender, receiver) = noise_pair();
        let first = seal_messages(sender, &["one", "two"]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            std::future::pending::<()>().await;
        });
        let socket = relay::connect(&url).await.unwrap();
        let relay = start_shared_relay(url, "token".into(), false, socket);
        let route = relay.route("pair_1");
        for payload in &first {
            dispatch_relay_response(
                &relay.inner,
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: payload.clone(),
                    droppable: Some(true),
                }),
            );
        }
        let mut channel = Channel::<(), Vec<u8>>::from_parts(
            Wire::SharedRelay {
                relay: relay.clone(),
                route,
            },
            "pair_1".into(),
            receiver,
            false,
            None,
        );
        assert_eq!(channel.receive_bytes().await.unwrap(), b"one");
        assert_eq!(channel.receive_bytes().await.unwrap(), b"two");
        server.abort();
    }

    fn noise_pair() -> (TransportState, TransportState) {
        let mut send_noise =
            snow::Builder::new("Noise_NN_25519_ChaChaPoly_SHA256".parse().unwrap())
                .build_initiator()
                .unwrap();
        let mut recv_noise =
            snow::Builder::new("Noise_NN_25519_ChaChaPoly_SHA256".parse().unwrap())
                .build_responder()
                .unwrap();
        let mut buf = [0u8; 256];
        let n = send_noise.write_message(&[], &mut buf).unwrap();
        recv_noise.read_message(&buf[..n], &mut [0u8; 256]).unwrap();
        let n = recv_noise.write_message(&[], &mut buf).unwrap();
        send_noise.read_message(&buf[..n], &mut [0u8; 256]).unwrap();
        (
            send_noise.into_transport_mode().unwrap(),
            recv_noise.into_transport_mode().unwrap(),
        )
    }

    fn seal_messages(mut sender: TransportState, texts: &[&str]) -> Vec<String> {
        texts
            .iter()
            .map(|text| {
                let mut sealed = vec![0u8; text.len() + 16];
                let len = sender.write_message(text.as_bytes(), &mut sealed).unwrap();
                encode_payload(&sealed[..len])
            })
            .collect()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn session_droppable_data_still_decrypts_in_order() {
        use futures_util::SinkExt;
        use peno_protocol::link::{Data, RelayResponse};
        use tokio::net::TcpListener;
        use tokio_tungstenite::tungstenite::Message;

        let mut send_noise =
            snow::Builder::new("Noise_NN_25519_ChaChaPoly_SHA256".parse().unwrap())
                .build_initiator()
                .unwrap();
        let mut recv_noise =
            snow::Builder::new("Noise_NN_25519_ChaChaPoly_SHA256".parse().unwrap())
                .build_responder()
                .unwrap();
        let mut buf = [0u8; 256];
        let n = send_noise.write_message(&[], &mut buf).unwrap();
        recv_noise.read_message(&buf[..n], &mut [0u8; 256]).unwrap();
        let n = recv_noise.write_message(&[], &mut buf).unwrap();
        send_noise.read_message(&buf[..n], &mut [0u8; 256]).unwrap();
        let mut sender = send_noise.into_transport_mode().unwrap();
        let receiver = recv_noise.into_transport_mode().unwrap();

        let mut seal = |text: &str| {
            let mut sealed = vec![0u8; text.len() + 16];
            let len = sender.write_message(text.as_bytes(), &mut sealed).unwrap();
            encode_payload(&sealed[..len])
        };
        let first = seal("first");
        let second = seal("second");
        let third = seal("third");
        let other_pairing = first.clone();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            for frame in [
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: first,
                    droppable: Some(true),
                }),
                Response::Data(Data {
                    pairing_id: "pair_other".into(),
                    payload: other_pairing,
                    droppable: Some(true),
                }),
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: second,
                    droppable: Some(true),
                }),
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload: third,
                    droppable: None,
                }),
            ] {
                let text = serde_json::to_string(&RelayResponse::new(frame)).unwrap();
                ws.send(Message::Text(text.into())).await.unwrap();
            }
            std::future::pending::<()>().await;
        });

        let socket = relay::connect(&url).await.unwrap();
        let mut channel = Channel::<(), Vec<u8>>::from_parts(
            Wire::Relay(socket),
            "pair_1".into(),
            receiver,
            false,
            None,
        );
        assert_eq!(channel.receive_bytes().await.unwrap(), b"first");
        assert_eq!(channel.receive_bytes().await.unwrap(), b"second");
        assert_eq!(channel.receive_bytes().await.unwrap(), b"third");
        server.abort();
    }

    #[test]
    fn prologue_golden_vectors_bind_transport_and_pairing() {
        assert_eq!(
            prologue(Transport::Relay, "host_01", "phone_01", "pair_01"),
            "peno-link-v2\nrelay\nhost_01\nphone_01\npair_01"
        );
        assert_eq!(
            prologue(Transport::Direct, "host_01", "phone_01", "pair_01"),
            "peno-link-v2\ndirect\nhost_01\nphone_01\npair_01"
        );
        assert_ne!(
            prologue(Transport::Relay, "host_01", "phone_01", "pair_01"),
            prologue(Transport::Direct, "host_01", "phone_01", "pair_01")
        );
        assert_eq!(READY, b"peno-link-v2:ready");
        assert_eq!(REJECT, b"peno-link-v2:reject");
    }

    #[test]
    fn sas_uses_the_first_four_hash_bytes() {
        assert_eq!(sas(&[0x0a, 0xbc, 0xde, 0xf1, 0x99]).unwrap(), "0ABC DEF1");
        assert_eq!(sas(&[1, 2, 3, 4]).unwrap(), "0102 0304");
        assert_eq!(sas(&[1, 2, 3]), None);
    }

    #[test]
    fn handshake_payload_size_is_bounded() {
        assert!(!handshake_size_valid(0));
        assert!(handshake_size_valid(1));
        assert!(handshake_size_valid(MAX_HANDSHAKE_BYTES));
        assert!(!handshake_size_valid(MAX_HANDSHAKE_BYTES + 1));
    }

    #[test]
    fn credentials_debug_redacts_secrets_and_accepts_missing_direct() {
        let credentials: Credentials = serde_json::from_str(
            r#"{"url":"wss://relay.example.com/v2/ws","device_id":"phone_01","token":"bearer_value","private_key":"private_value","public_key":"public_value","pairing_id":"pair_01","peer_id":"host_01","peer_key":"peer_value","secret":"psk_value"}"#,
        )
        .unwrap();
        let debug = format!("{credentials:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("bearer_value"));
        assert!(!debug.contains("private_value"));
        assert!(!debug.contains("psk_value"));
        assert!(credentials.direct.is_empty());
        assert_eq!(credentials.last_direct, None);
    }

    #[test]
    fn offer_ttl_constant_is_used() {
        assert_eq!(peno_protocol::link::OFFER_TTL_SECONDS, 300);
    }
    #[test]
    fn direct_candidates_prefer_last_successful_then_saved_order() {
        let identity = Identity::generate().unwrap();
        let credentials = Credentials {
            url: String::new(),
            device_id: identity.device_id.clone(),
            token: String::new(),
            private_key: identity.private_key.clone(),
            public_key: identity.public_key.clone(),
            pairing_id: "pair_01".into(),
            peer_id: "host_01".into(),
            peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            direct: vec![
                "ws://192.168.1.10:6769/v2/link".into(),
                "ws://192.168.1.20:6769/v2/link".into(),
            ],
            last_direct: Some("ws://192.168.1.20:6769/v2/link".into()),
        };
        assert_eq!(
            direct_candidates(&credentials),
            vec![
                "ws://192.168.1.20:6769/v2/link".to_owned(),
                "ws://192.168.1.10:6769/v2/link".to_owned(),
            ]
        );
    }

    #[test]
    fn credentials_validation_accepts_direct_only_and_rejects_partial_relay() {
        let identity = Identity::generate().unwrap();
        let base = Credentials {
            url: String::new(),
            device_id: identity.device_id.clone(),
            token: String::new(),
            private_key: identity.private_key.clone(),
            public_key: identity.public_key.clone(),
            pairing_id: "pair_01".into(),
            peer_id: "host_01".into(),
            peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            direct: vec!["ws://192.168.1.10:6769/v2/link".into()],
            last_direct: None,
        };
        assert!(credential_identity(&base).is_ok());
        let mut missing_direct = base.clone();
        missing_direct.direct.clear();
        assert!(matches!(
            credential_identity(&missing_direct),
            Err(Failure::Invitation)
        ));
        let mut partial_relay = base.clone();
        partial_relay.url = "wss://relay.example.com/v2/ws".into();
        assert!(matches!(
            credential_identity(&partial_relay),
            Err(Failure::Invitation)
        ));
        partial_relay.token = "token".into();
        assert!(credential_identity(&partial_relay).is_ok());
    }
    #[tokio::test(flavor = "current_thread")]
    async fn ensure_relay_token_recovers_from_stale_token_and_conflict() {
        use futures_util::{SinkExt, StreamExt};
        use tokio::net::TcpListener;
        use tokio_tungstenite::tungstenite::Message;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
        let relay_url = url.clone();
        // Simulate a relay DB that knows device_id "taken" with an unknown token.
        let server = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(Message::Text(text))) = ws.next().await {
                        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                        let kind = v["type"].as_str().unwrap_or("");
                        if kind != "hello" {
                            let _ = ws.send(Message::Text(
                                serde_json::json!({"v": 2, "type": "error", "error": "bad_frame"})
                                    .to_string().into(),
                            )).await;
                            break;
                        }
                        let id = v["device_id"].as_str().unwrap_or("");
                        let token = v["token"].as_str().unwrap_or("");
                        if !token.is_empty() {
                            if id == "good-host" && token == "valid-token" {
                                let _ = ws.send(Message::Text(
                                    serde_json::json!({"v": 2, "type": "welcome", "device_id": id, "role": "host", "push": false})
                                        .to_string().into(),
                                )).await;
                                continue;
                            }
                            let _ = ws.send(Message::Text(
                                serde_json::json!({"v": 2, "type": "error", "error": "unauthorized"})
                                    .to_string().into(),
                            )).await;
                            break;
                        }
                        if id == "taken" {
                            let _ = ws.send(Message::Text(
                                serde_json::json!({"v": 2, "type": "error", "error": "device_conflict"})
                                    .to_string().into(),
                            )).await;
                            break;
                        }
                        let _ = ws
                            .send(Message::Text(
                                serde_json::json!({
                                    "v": 2, "type": "welcome", "device_id": id, "role": "host",
                                    "push": false, "token": format!("issued-{id}")
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                });
            }
            let _ = relay_url;
        });

        // 1. Reused id without a saved token gets device_conflict, so identity rotates.
        let mut identity = Identity::generate().unwrap();
        identity.device_id = "taken".into();
        let token = ensure_relay_token(&url, &mut identity, None).await.unwrap();
        assert_ne!(identity.device_id, "taken");
        assert_eq!(token, format!("issued-{}", identity.device_id));

        // 2. Stale saved token is rejected on reconnect and falls back to fresh registration.
        let before = identity.device_id.clone();
        let token = ensure_relay_token(&url, &mut identity, Some("stale-token"))
            .await
            .unwrap();
        assert_eq!(identity.device_id, before);
        assert_eq!(token, format!("issued-{before}"));
        server.abort();
    }
}
