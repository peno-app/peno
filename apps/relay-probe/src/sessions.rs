//! One-use, mutually confirmed session links, independent of the echo diagnostic.
use super::{
    Failure, Result, Socket, URL_SAFE_NO_PAD as B64, app, connect, endpoint, read, register_key,
    revoke, send, splice,
};
use base64::Engine;
use native_agent_protocol::envelope::{
    Data, PairHandshake, PairState, Pairing, Request, Response, Role,
};
use serde::{Serialize, de::DeserializeOwned};
use snow::{Builder, HandshakeState, TransportState};
use std::{
    marker::PhantomData,
    ops::{Deref, DerefMut},
    time::Duration,
};
use tokio::{sync::oneshot, time::timeout};

const SETUP: Duration = Duration::from_secs(15);
const PAIR: Duration = Duration::from_secs(300);
const READY: &[u8] = b"sessions-v1:confirmed";

pub type Host = Channel<app::Update, app::Query>;
pub type Phone = Channel<app::Query, app::Update>;

/// Also revoke if a window closes or a pending connection is cancelled.
struct Disposable(Option<Socket>);
impl Drop for Disposable {
    fn drop(&mut self) {
        if let (Some(mut ws), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current())
        {
            runtime.spawn(async move { revoke(&mut ws).await });
        }
    }
}
impl Deref for Disposable {
    type Target = Socket;
    fn deref(&self) -> &Socket {
        self.0.as_ref().unwrap()
    }
}
impl DerefMut for Disposable {
    fn deref_mut(&mut self) -> &mut Socket {
        self.0.as_mut().unwrap()
    }
}

pub struct Channel<Out, In> {
    ws: Disposable,
    id: String,
    cipher: TransportState,
    direction: PhantomData<(Out, In)>,
}

impl<Out: Serialize, In: DeserializeOwned> Channel<Out, In> {
    pub async fn send(&mut self, value: &Out) -> Result<()> {
        self.write(&serde_json::to_vec(value).map_err(|_| Failure::Protocol)?)
            .await
    }

    pub async fn recv(&mut self) -> Result<In> {
        serde_json::from_slice(&self.receive().await?).map_err(|_| Failure::Protocol)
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
        let data = match read(&mut self.ws).await? {
            Response::Data(data) if data.pairing_id == self.id && data.droppable.is_none() => data,
            Response::Unpaired { .. } | Response::SpliceStatus { online: false, .. } => {
                return Err(Failure::Transport);
            }
            _ => return Err(Failure::Protocol),
        };
        let sealed = B64.decode(data.payload).map_err(|_| Failure::Protocol)?;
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

/// Both callbacks run on the calling task. The UI must explicitly confirm the same SAS on both ends.
pub async fn host(
    url: &str,
    invitation: impl FnOnce(String),
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<Host> {
    establish(url, None, invitation, verify).await
}

pub async fn phone(
    url: &str,
    invitation: &str,
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<Phone> {
    establish(url, Some(Invite::parse(invitation)?), |_| {}, verify).await
}

async fn establish<Out: Serialize, In: DeserializeOwned>(
    url: &str,
    invite: Option<Invite>,
    publish: impl FnOnce(String),
    verify: impl FnOnce(String, oneshot::Sender<()>),
) -> Result<Channel<Out, In>> {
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
    let (mut ws, device, secret) = timeout(SETUP, async {
        let mut ws = Disposable(Some(connect(&url).await?));
        let device = register_key(&mut ws, role, &public, "Native Agent sessions").await?;
        if !valid_id(&device) {
            return Err(Failure::Protocol);
        }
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
            let ticket = format!("chat1:{device}:{public}:{code}:{}", B64.encode(secret));
            Invite::parse(&ticket)?;
            publish(ticket);
            secret
        };
        Ok((ws, device, secret))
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
        (&device, &peer.peer_id)
    } else {
        (&peer.peer_id, &device)
    };
    // Android's emulator alias and the Mac's loopback address refer to the same local relay.
    let relay = url.replace("ws://10.0.2.2:", "ws://127.0.0.1:");
    let context = format!("sessions-v1\n{relay}\n{host}\n{phone}\n{}", peer.pairing_id);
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
    let hash = noise.get_handshake_hash();
    let sas = format!(
        "{:02X}{:02X} {:02X}{:02X}",
        hash[0], hash[1], hash[2], hash[3]
    );
    let (tx, rx) = oneshot::channel();
    verify(sas, tx);
    timeout(PAIR, confirm(&mut ws, &peer, rx))
        .await
        .map_err(|_| Failure::Timeout)??;
    timeout(SETUP, async {
        let id = splice(&mut ws, peer.pairing_id).await?;
        let cipher = noise.into_transport_mode().map_err(|_| Failure::Mismatch)?;
        let mut link = Channel {
            ws,
            id,
            cipher,
            direction: PhantomData,
        };
        // Relay status alone cannot attest to the other user's confirmation.
        link.write(READY).await?;
        if link.receive().await? != READY {
            return Err(Failure::Mismatch);
        }
        Ok(link)
    })
    .await
    .map_err(|_| Failure::Timeout)?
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
