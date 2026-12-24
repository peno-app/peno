//! One-use, mutually confirmed session links with persisted device credentials.
use super::{
    Failure, Result, Socket, URL_SAFE_NO_PAD as B64, app, connect, endpoint, read, reconnect_key,
    register_key, revoke, send, splice,
};
use base64::Engine;
use peno_protocol::envelope::{Data, PairHandshake, PairState, Pairing, Request, Response, Role};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use snow::{Builder, HandshakeState, TransportState};
use std::{
    collections::VecDeque,
    marker::PhantomData,
    ops::{Deref, DerefMut},
    time::Duration,
};
use tokio::{sync::oneshot, time::timeout};

const SETUP: Duration = Duration::from_secs(15);
const PAIR: Duration = Duration::from_secs(300);
const RESUME: Duration = Duration::from_secs(6);
const READY: &[u8] = b"sessions-v1:confirmed";

pub type Host = Channel<app::Update, app::HostFrame>;
pub type Phone = Channel<app::Query, app::Update>;

/// Saved after a successful pairing. The device token authenticates this device
/// to the relay; the Noise static key and PSK authenticate the peer on resume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
}

pub async fn revoke_host_credentials(credentials: &Credentials) -> Result<()> {
    revoke_credentials(credentials, Role::Host).await
}

pub async fn revoke_phone_credentials(credentials: &Credentials) -> Result<()> {
    revoke_credentials(credentials, Role::Mobile).await
}

/// Revoke a persisted device without needing an established session channel.
async fn revoke_credentials(credentials: &Credentials, role: Role) -> Result<()> {
    let url = endpoint(&credentials.url)?;
    timeout(SETUP, async {
        let mut ws = Disposable::persistent(connect(&url).await?);
        reconnect_key(&mut ws, role, &credentials.device_id, &credentials.token).await?;
        send(&mut ws, Request::DeviceRevoke {}).await
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

/// Also revoke ephemeral identities if pairing or the first link never completed.
struct Disposable {
    socket: Option<Socket>,
    revoke_on_drop: bool,
}

impl Disposable {
    fn ephemeral(socket: Socket) -> Self {
        Self {
            socket: Some(socket),
            revoke_on_drop: true,
        }
    }

    fn persistent(socket: Socket) -> Self {
        Self {
            socket: Some(socket),
            revoke_on_drop: false,
        }
    }

    fn keep(&mut self) {
        self.revoke_on_drop = false;
    }
}

impl Drop for Disposable {
    fn drop(&mut self) {
        if self.revoke_on_drop {
            if let (Some(mut ws), Ok(runtime)) =
                (self.socket.take(), tokio::runtime::Handle::try_current())
            {
                runtime.spawn(async move { revoke(&mut ws).await });
            }
        }
    }
}

impl Deref for Disposable {
    type Target = Socket;
    fn deref(&self) -> &Socket {
        self.socket.as_ref().unwrap()
    }
}
impl DerefMut for Disposable {
    fn deref_mut(&mut self) -> &mut Socket {
        self.socket.as_mut().unwrap()
    }
}

pub struct Channel<Out, In> {
    ws: Disposable,
    id: String,
    cipher: TransportState,
    direction: PhantomData<(Out, In)>,
    push_supported: bool,
    pending: VecDeque<In>,
}

impl Phone {
    pub fn push_supported(&self) -> bool {
        self.push_supported
    }

    pub async fn send_aux(&mut self, frame: &app::PhoneFrame) -> Result<()> {
        self.write(&serde_json::to_vec(frame).map_err(|_| Failure::Protocol)?)
            .await
    }
}

impl<Out: Serialize, In: DeserializeOwned> Channel<Out, In> {
    pub async fn send(&mut self, value: &Out) -> Result<()> {
        self.write(&serde_json::to_vec(value).map_err(|_| Failure::Protocol)?)
            .await
    }

    pub async fn recv(&mut self) -> Result<In> {
        if let Some(value) = self.pending.pop_front() {
            return Ok(value);
        }
        serde_json::from_slice(&self.receive().await?).map_err(|_| Failure::Protocol)
    }

    /// Register this phone's push token with the relay, if supported.
    pub async fn register_push(&mut self, token: &str) -> Result<()> {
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

    /// Ask the relay to wake the paired phone; returns whether a wake was accepted.
    pub async fn push_request(&mut self) -> Result<bool> {
        match self
            .control(Request::PushRequest {
                pairing_id: self.id.clone(),
            })
            .await?
        {
            Response::PushResult { pairing_id, sent } if pairing_id == self.id => Ok(sent),
            _ => Err(Failure::Protocol),
        }
    }

    /// Best-effort revoke of this device; the pairing is removed by the relay.
    pub async fn revoke(&mut self) {
        let _ = timeout(SETUP, send(&mut self.ws, Request::DeviceRevoke {})).await;
        self.ws.keep();
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > app::MAX_FRAME_BYTES {
            return Err(Failure::Protocol);
        }
        let mut sealed = vec![0; bytes.len() + 16];
        let len = self
            .cipher
            .write_message(bytes, &mut sealed)
            .map_err(|_| Failure::Protocol)?;
        let frame = Request::Data(Data {
            pairing_id: self.id.clone(),
            payload: B64.encode(&sealed[..len]),
            droppable: None,
        });
        timeout(SETUP, send(&mut self.ws, frame))
            .await
            .map_err(|_| Failure::Timeout)?
    }

    async fn receive(&mut self) -> Result<Vec<u8>> {
        let data = loop {
            match read(&mut self.ws).await? {
                Response::Data(data) if data.pairing_id == self.id && data.droppable.is_none() => {
                    break data;
                }
                Response::SpliceStatus { pairing_id, online } if pairing_id == self.id => {
                    if online {
                        continue;
                    }
                    return Err(Failure::PeerOffline);
                }
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                _ => return Err(Failure::Protocol),
            }
        };
        self.decrypt(&data)
    }

    fn decrypt(&mut self, data: &Data) -> Result<Vec<u8>> {
        let sealed = B64.decode(&data.payload).map_err(|_| Failure::Protocol)?;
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

    // Sends a control request while preserving any interleaved application frames.
    async fn control(&mut self, frame: Request) -> Result<Response> {
        timeout(SETUP, send(&mut self.ws, frame))
            .await
            .map_err(|_| Failure::Timeout)??;
        loop {
            match read(&mut self.ws).await? {
                Response::Data(data) if data.pairing_id == self.id && data.droppable.is_none() => {
                    let bytes = self.decrypt(&data)?;
                    let value = serde_json::from_slice(&bytes).map_err(|_| Failure::Protocol)?;
                    self.pending.push_back(value);
                }
                Response::SpliceStatus { pairing_id, online } if pairing_id == self.id => {
                    if online {
                        continue;
                    }
                    return Err(Failure::PeerOffline);
                }
                Response::Unpaired { .. } => return Err(Failure::Invitation),
                other => return Ok(other),
            }
        }
    }
}

struct Invite {
    host: String,
    key: String,
    code: String,
    // This capability is delivered out of band, never via the relay.
    secret: [u8; 32],
}

impl Invite {
    fn parse(raw: &str) -> Result<Self> {
        let mut parts = raw.trim().split(':');
        let fields = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        );
        let (Some("chat1"), Some(host), Some(key), Some(code), Some(secret), None) = fields else {
            return Err(Failure::Invitation);
        };
        if !valid_id(host)
            || code.is_empty()
            || code.len() > 64
            || !code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(Failure::Invitation);
        }
        key_bytes(key).map_err(|_| Failure::Invitation)?;
        let secret = B64
            .decode(secret)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or(Failure::Invitation)?;
        Ok(Self {
            host: host.into(),
            key: key.into(),
            code: code.into(),
            secret,
        })
    }
}

/// Local format check only. The relay and both peers still have to verify the invitation.
pub fn is_session_invitation(raw: &str) -> bool {
    Invite::parse(raw).is_ok()
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}

fn key_bytes(key: &str) -> Result<[u8; 32]> {
    B64.decode(key)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or(Failure::Mismatch)
}

fn psk(text: &str) -> Result<[u8; 32]> {
    B64.decode(text)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or(Failure::Invitation)
}

fn prologue(url: &str, host: &str, phone: &str, pairing_id: &str) -> String {
    // Android's emulator alias and the Mac's loopback address refer to the same local relay.
    let relay = url.replace("ws://10.0.2.2:", "ws://127.0.0.1:");
    format!("sessions-v1\n{relay}\n{host}\n{phone}\n{pairing_id}")
}

fn sas(noise: &HandshakeState) -> String {
    let hash = noise.get_handshake_hash();
    format!(
        "{:02X}{:02X} {:02X}{:02X}",
        hash[0], hash[1], hash[2], hash[3]
    )
}

/// First pairing only. Both callbacks run on the calling task; the UI must
/// explicitly confirm the same SAS on both ends.
pub async fn host_pair(
    url: &str,
    invitation: impl FnOnce(String),
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Host, Credentials)> {
    establish_pair(url, None, invitation, verify).await
}

/// First pairing only. Both callbacks run on the calling task; the UI must
/// explicitly confirm the same SAS on both ends.
pub async fn phone_pair(
    url: &str,
    invitation: &str,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Phone, Credentials)> {
    establish_pair(url, Some(Invite::parse(invitation)?), |_| {}, verify).await
}

/// Reconnect with saved credentials. Both pinned keys and the PSK authenticate
/// the peer without another invitation or SAS prompt.
pub async fn host_resume(credentials: &Credentials) -> Result<Host> {
    establish_resume(credentials, Role::Host).await
}

/// Send one push wake request using the host device credentials. Call only
/// while the host has no other live connection to this relay; a new
/// authenticated connection replaces the previous one for the same device.
pub async fn host_push(credentials: &Credentials) -> Result<bool> {
    let url = endpoint(&credentials.url)?;
    timeout(SETUP, async {
        let mut ws = Disposable::persistent(connect(&url).await?);
        reconnect_key(
            &mut ws,
            Role::Host,
            &credentials.device_id,
            &credentials.token,
        )
        .await?;
        send(
            &mut ws,
            Request::PushRequest {
                pairing_id: credentials.pairing_id.clone(),
            },
        )
        .await?;
        match read(&mut ws).await? {
            Response::PushResult { pairing_id, sent } if pairing_id == credentials.pairing_id => {
                Ok(sent)
            }
            _ => Err(Failure::Protocol),
        }
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

/// Reconnect with saved credentials. Both pinned keys and the PSK authenticate
/// the peer without another invitation or SAS prompt.
pub async fn phone_resume(credentials: &Credentials) -> Result<Phone> {
    establish_resume(credentials, Role::Mobile).await
}

async fn establish_pair<Out: Serialize, In: DeserializeOwned>(
    url: &str,
    invite: Option<Invite>,
    publish: impl FnOnce(String),
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<(Channel<Out, In>, Credentials)> {
    let url = endpoint(url)?;
    let role = if invite.is_some() {
        Role::Mobile
    } else {
        Role::Host
    };
    let builder = Builder::new(
        "Noise_KKpsk0_25519_ChaChaPoly_SHA256"
            .parse()
            .map_err(|_| Failure::Protocol)?,
    );
    let keys = builder.generate_keypair().map_err(|_| Failure::Protocol)?;
    let public = B64.encode(&keys.public);
    let (mut ws, device_id, token, secret, push_supported) = timeout(SETUP, async {
        let mut ws = Disposable::ephemeral(connect(&url).await?);
        let welcome = register_key(&mut ws, role, &public, "Peno sessions").await?;
        if !valid_id(&welcome.device_id) {
            return Err(Failure::Protocol);
        }
        let token = welcome.token.ok_or(Failure::Protocol)?;
        let secret = if let Some(ticket) = &invite {
            send(
                &mut ws,
                Request::PairClaim {
                    code: ticket.code.clone(),
                },
            )
            .await?;
            ticket.secret
        } else {
            send(&mut ws, Request::PairRegister {}).await?;
            let Response::PairCode { code, .. } = read(&mut ws).await? else {
                return Err(Failure::Protocol);
            };
            let mut secret = [0; 32];
            getrandom::fill(&mut secret).map_err(|_| Failure::Protocol)?;
            let ticket = format!(
                "chat1:{}:{}:{}:{}",
                welcome.device_id,
                public,
                code,
                B64.encode(&secret)
            );
            Invite::parse(&ticket)?;
            publish(ticket);
            secret
        };
        Ok((ws, welcome.device_id, token, secret, welcome.push))
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    let wait = if role == Role::Host { PAIR } else { SETUP };
    let Response::PairStatus(peer) = timeout(wait, read(&mut ws))
        .await
        .map_err(|_| Failure::Timeout)??
    else {
        return Err(Failure::Protocol);
    };
    if peer.confirmed
        || !matches!(peer.state, PairState::Pending { .. })
        || !valid_id(&peer.peer_id)
        || !valid_id(&peer.pairing_id)
    {
        return Err(Failure::Protocol);
    }
    if let Some(ticket) = &invite
        && (ticket.host != peer.peer_id || ticket.key != peer.public_key)
    {
        return Err(Failure::Mismatch);
    }
    let (host, phone) = if role == Role::Host {
        (&device_id, &peer.peer_id)
    } else {
        (&peer.peer_id, &device_id)
    };
    let context = prologue(&url, host, phone, &peer.pairing_id);
    let remote = key_bytes(&peer.public_key)?;
    let builder = builder
        .local_private_key(&keys.private)
        .and_then(|b| b.remote_public_key(&remote))
        .and_then(|b| b.psk(0, &secret))
        .and_then(|b| b.prologue(context.as_bytes()))
        .map_err(|_| Failure::Protocol)?;
    let mut noise = match role {
        Role::Host => builder.build_responder(),
        Role::Mobile => builder.build_initiator(),
    }
    .map_err(|_| Failure::Protocol)?;
    timeout(SETUP, handshake(&mut ws, &peer.pairing_id, &mut noise))
        .await
        .map_err(|_| Failure::Timeout)??;
    let code = sas(&noise);
    let (tx, rx) = oneshot::channel();
    verify(code, tx);
    timeout(PAIR, confirm(&mut ws, &peer, rx))
        .await
        .map_err(|_| Failure::Timeout)??;
    let credentials = Credentials {
        url: url.clone(),
        device_id: device_id.clone(),
        token,
        private_key: B64.encode(&keys.private),
        public_key: public.clone(),
        pairing_id: peer.pairing_id.clone(),
        peer_id: peer.peer_id.clone(),
        peer_key: peer.public_key.clone(),
        secret: B64.encode(&secret),
    };
    let pair_id = peer.pairing_id.clone();
    let link = timeout(SETUP, async {
        let id = splice(&mut ws, pair_id).await?;
        finish_transport(ws, id, noise, push_supported).await
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    Ok((link, credentials))
}

async fn establish_resume<Out: Serialize, In: DeserializeOwned>(
    credentials: &Credentials,
    role: Role,
) -> Result<Channel<Out, In>> {
    let url = endpoint(&credentials.url)?;
    if !valid_id(&credentials.device_id)
        || !valid_id(&credentials.peer_id)
        || !valid_id(&credentials.pairing_id)
        || credentials.token.is_empty()
    {
        return Err(Failure::Invitation);
    }
    let private = key_bytes(&credentials.private_key).map_err(|_| Failure::Invitation)?;
    key_bytes(&credentials.public_key).map_err(|_| Failure::Invitation)?;
    let peer_key = key_bytes(&credentials.peer_key).map_err(|_| Failure::Invitation)?;
    let secret = psk(&credentials.secret)?;
    let (mut ws, push_supported) = timeout(SETUP, async {
        let mut ws = Disposable::persistent(connect(&url).await?);
        let welcome =
            reconnect_key(&mut ws, role, &credentials.device_id, &credentials.token).await?;
        if welcome.device_id != credentials.device_id {
            return Err(Failure::Mismatch);
        }
        Ok((ws, welcome.push))
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    let (host, phone) = match role {
        Role::Host => (&credentials.device_id, &credentials.peer_id),
        Role::Mobile => (&credentials.peer_id, &credentials.device_id),
    };
    let context = prologue(&url, host, phone, &credentials.pairing_id);
    let builder = Builder::new(
        "Noise_KKpsk0_25519_ChaChaPoly_SHA256"
            .parse()
            .map_err(|_| Failure::Protocol)?,
    )
    .local_private_key(&private)
    .and_then(|b| b.remote_public_key(&peer_key))
    .and_then(|b| b.psk(0, &secret))
    .and_then(|b| b.prologue(context.as_bytes()))
    .map_err(|_| Failure::Protocol)?;
    let mut noise = match role {
        Role::Host => builder.build_responder(),
        Role::Mobile => builder.build_initiator(),
    }
    .map_err(|_| Failure::Protocol)?;
    timeout(RESUME, async {
        splice(&mut ws, credentials.pairing_id.clone()).await?;
        handshake(&mut ws, &credentials.pairing_id, &mut noise).await?;
        finish_transport(ws, credentials.pairing_id.clone(), noise, push_supported).await
    })
    .await
    .map_err(|_| Failure::PeerOffline)?
}

async fn finish_transport<Out: Serialize, In: DeserializeOwned>(
    ws: Disposable,
    pairing_id: String,
    noise: HandshakeState,
    push_supported: bool,
) -> Result<Channel<Out, In>> {
    let cipher = noise.into_transport_mode().map_err(|_| Failure::Mismatch)?;
    let mut link = Channel {
        ws,
        id: pairing_id,
        cipher,
        direction: PhantomData,
        push_supported,
        pending: VecDeque::new(),
    };
    // Relay status alone cannot attest to the other user's confirmation.
    link.write(READY).await?;
    if link.receive().await? != READY {
        return Err(Failure::Mismatch);
    }
    link.ws.keep();
    Ok(link)
}

async fn handshake(ws: &mut Socket, id: &str, noise: &mut HandshakeState) -> Result<()> {
    let mut buf = [0; 256];
    while !noise.is_handshake_finished() {
        if noise.is_my_turn() {
            let n = noise
                .write_message(&[], &mut buf)
                .map_err(|_| Failure::Mismatch)?;
            send(
                ws,
                Request::PairHandshake(PairHandshake {
                    pairing_id: id.into(),
                    payload: B64.encode(&buf[..n]),
                }),
            )
            .await?;
        } else {
            let Response::PairHandshake(msg) = read(ws).await? else {
                return Err(Failure::Protocol);
            };
            if msg.pairing_id != id || msg.payload.len() > 256 {
                return Err(Failure::Mismatch);
            }
            let raw = B64.decode(msg.payload).map_err(|_| Failure::Protocol)?;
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

async fn confirm(
    ws: &mut Socket,
    peer: &Pairing,
    mut approval: oneshot::Receiver<()>,
) -> Result<()> {
    let mut confirmed = false;
    loop {
        tokio::select! {
            ok = &mut approval, if !confirmed => {
                ok.map_err(|_| Failure::Cancelled)?;
                confirmed = true;
                send(ws, Request::PairConfirm { pairing_id: peer.pairing_id.clone() }).await?;
            }
            result = read(ws) => match result? {
                Response::PairStatus(p) if p.pairing_id == peer.pairing_id && p.peer_id == peer.peer_id && p.public_key == peer.public_key => {
                    if matches!(p.state, PairState::Active {}) {
                        return if confirmed && p.confirmed { Ok(()) } else { Err(Failure::Mismatch) };
                    }
                }
                Response::Unpaired { .. } => return Err(Failure::Cancelled),
                _ => return Err(Failure::Mismatch),
            }
        }
    }
}
