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

mod direct;
mod host;
mod phone;
pub use host::{host_pair_relay_shared, host_push_shared, host_resume_shared};
pub use phone::{phone_pair, phone_resume, phone_resume_direct, phone_resume_with_hint, unpair};
mod relay_pool;
#[cfg(test)]
use direct::direct_candidates;
pub use direct::{DirectResponder, direct_server_handshake};
use direct::{
    finish_direct_phone_pair, prepare_direct_pair_candidates, prepare_direct_resume_candidates,
};

use relay_pool::*;
pub use relay_pool::{
    SharedRelay, connect_host_relay, ensure_phone_relay_token, ensure_relay_token,
};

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
    /// Receive either a view update or an out-of-band host event such as a latency pong.
    pub async fn recv_event(&mut self) -> Result<app::HostOut, Failure> {
        if let Some(update) = self.pending.pop_front() {
            return Ok(app::HostOut::Update(Box::new(update)));
        }
        serde_json::from_slice(&self.receive_bytes().await?).map_err(|_| Failure::Protocol)
    }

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

impl Channel<app::Update, app::HostFrame> {
    /// Send a host-to-phone event without wrapping it in a view update.
    pub async fn send_event(&mut self, event: &app::HostEvent) -> Result<(), Failure> {
        self.send_bytes(&serde_json::to_vec(event).map_err(|_| Failure::Protocol)?)
            .await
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
                Response::SpliceStatus { pairing_id: id, .. } if id == pairing_id => continue,
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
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

    #[tokio::test(flavor = "current_thread")]
    async fn phone_recv_event_separates_pongs_from_updates() {
        let (sender, receiver) = noise_pair();
        let frames = seal_messages(
            sender,
            &[
                r#"{"type":"pong","id":7}"#,
                r#"{"reply":0,"view":{"type":"error","reason":"busy"}}"#,
            ],
        );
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
        for payload in frames {
            dispatch_relay_response(
                &relay.inner,
                Response::Data(Data {
                    pairing_id: "pair_1".into(),
                    payload,
                    droppable: None,
                }),
            );
        }
        let mut channel = Phone::from_parts(
            Wire::SharedRelay { relay, route },
            "pair_1".into(),
            receiver,
            false,
            None,
        );
        assert_eq!(
            channel.recv_event().await.unwrap(),
            app::HostOut::Event(app::HostEvent::Pong { id: 7 })
        );
        assert_eq!(
            channel.recv_event().await.unwrap(),
            app::HostOut::Update(Box::new(app::Update {
                reply: 0,
                view: app::View::Error {
                    reason: app::Problem::Busy,
                },
            }))
        );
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
