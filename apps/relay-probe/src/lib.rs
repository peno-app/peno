//! Shared WebSocket transport. Diagnostic identities never carry session data.
pub use native_agent_protocol::app;
pub mod sessions;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use native_agent_protocol::envelope::{
    Data, ErrorCode, Hello, PairState, Pairing, RelayRequest, RelayResponse, Request, Response,
    Role,
};
use tokio::{net::TcpStream, sync::oneshot, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Error, Message, protocol::WebSocketConfig},
};
use url::{Host, Url};

pub const DEFAULT_URL: &str = if cfg!(target_os = "android") {
    "ws://10.0.2.2:8080/v1/ws"
} else {
    "ws://127.0.0.1:8080/v1/ws"
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Address,
    Invitation,
    Transport,
    Tls,
    Timeout,
    RateLimited,
    Rejected,
    Protocol,
    Mismatch,
    Cancelled,
}

type Result<T> = std::result::Result<T, Failure>;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn endpoint(input: &str) -> Result<String> {
    let mut url = Url::parse(input.trim()).map_err(|_| Failure::Address)?;
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.octets() == [10, 0, 2, 2],
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => return Err(Failure::Address),
    };
    if !(url.scheme() == "wss" || (local && url.scheme() == "ws"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/" | "/v1/ws")
    {
        return Err(Failure::Address);
    }
    url.set_path("/v1/ws");
    Ok(url.into())
}

// The marker keeps diagnostics separate from regular keys. It is not a trust credential.
const MARKER: &[u8] = b"NSH-probe-v1:";
fn sample(prefix: &[u8]) -> Result<String> {
    let mut bytes = [0; 32];
    bytes[..prefix.len()].copy_from_slice(prefix);
    getrandom::fill(&mut bytes[prefix.len()..]).map_err(|_| Failure::Protocol)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn marked(value: &str, prefix: &[u8]) -> bool {
    value.len() == 43
        && URL_SAFE_NO_PAD
            .decode(value)
            .is_ok_and(|b| b.len() == 32 && b.starts_with(prefix))
}

// Never put a server response, token, pairing code or the input URL into a log.
fn transport(error: Error) -> Failure {
    match error {
        Error::Http(response) if response.status() == 429 => Failure::RateLimited,
        Error::Tls(_) => Failure::Tls,
        _ => Failure::Transport,
    }
}

async fn connect(url: &str) -> Result<Socket> {
    let config = WebSocketConfig::default().max_message_size(Some(256 << 10));
    let (socket, _) = connect_async_with_config(url, Some(config), true)
        .await
        .map_err(transport)?;
    Ok(socket)
}

async fn send(socket: &mut Socket, frame: Request) -> Result<()> {
    let text = serde_json::to_string(&RelayRequest::new(frame)).map_err(|_| Failure::Protocol)?;
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(transport)
}

async fn read(socket: &mut Socket) -> Result<Response> {
    loop {
        let message = socket
            .next()
            .await
            .ok_or(Failure::Transport)?
            .map_err(transport)?;
        let text = match message {
            Message::Text(text) => text,
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => return Err(Failure::Transport),
            _ => return Err(Failure::Protocol),
        };
        let frame: RelayResponse = serde_json::from_str(&text).map_err(|_| Failure::Protocol)?;
        return match frame.frame {
            Response::Error {
                error: ErrorCode::RateLimited,
                ..
            } => Err(Failure::RateLimited),
            Response::Error {
                error: ErrorCode::InvalidCode
                | ErrorCode::Unauthorized
                | ErrorCode::Forbidden
                | ErrorCode::InvalidPairing,
                ..
            } => Err(Failure::Invitation),
            Response::Error {
                error: ErrorCode::PeerOffline,
                ..
            } => Err(Failure::Transport),
            Response::Error { .. } => Err(Failure::Rejected),
            other => Ok(other),
        };
    }
}

pub(crate) struct Welcome {
    pub device_id: String,
    pub token: Option<String>,
    #[allow(dead_code)]
    pub push: bool,
}

async fn hello(socket: &mut Socket, frame: Hello, role: Role) -> Result<Welcome> {
    send(socket, Request::Hello(frame)).await?;
    match read(socket).await? {
        Response::Welcome {
            device_id,
            role: actual,
            push,
            token,
        } if role == actual && !device_id.is_empty() => Ok(Welcome {
            device_id,
            token,
            push,
        }),
        _ => Err(Failure::Protocol),
    }
}

async fn register_key(socket: &mut Socket, role: Role, key: &str, name: &str) -> Result<Welcome> {
    let welcome = hello(
        socket,
        Hello::Register {
            role,
            public_key: key.into(),
            name: Some(name.into()),
        },
        role,
    )
    .await?;
    if !welcome.token.as_deref().is_some_and(|token| !token.is_empty()) {
        return Err(Failure::Protocol);
    }
    Ok(welcome)
}

async fn reconnect_key(
    socket: &mut Socket,
    role: Role,
    device_id: &str,
    token: &str,
) -> Result<Welcome> {
    if device_id.is_empty() || token.is_empty() {
        return Err(Failure::Invitation);
    }
    let welcome = hello(
        socket,
        Hello::Reconnect {
            device_id: device_id.into(),
            token: token.into(),
        },
        role,
    )
    .await?;
    if welcome.device_id != device_id || welcome.token.is_some() {
        return Err(Failure::Protocol);
    }
    Ok(welcome)
}

async fn register(socket: &mut Socket, role: Role) -> Result<String> {
    let key = sample(MARKER)?;
    register_key(socket, role, &key, "NSH relay probe").await?;
    Ok(key)
}

// Only accept invitations copied from a diagnostic, never a bare production pairing code.
fn invitation(text: &str) -> Result<(&str, &str)> {
    let (key, code) = text
        .trim()
        .strip_prefix("test1:")
        .and_then(|s| s.split_once(':'))
        .ok_or(Failure::Invitation)?;
    if !marked(key, MARKER)
        || code.is_empty()
        || code.len() > 64
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(Failure::Invitation);
    }
    Ok((key, code))
}

async fn status(socket: &mut Socket, confirmed: bool, active: bool) -> Result<Pairing> {
    match read(socket).await? {
        Response::PairStatus(p)
            if !p.pairing_id.is_empty()
                && !p.peer_id.is_empty()
                && marked(&p.public_key, MARKER)
                && p.confirmed == confirmed
                && matches!(p.state, PairState::Active {}) == active =>
        {
            Ok(p)
        }
        _ => Err(Failure::Protocol),
    }
}

async fn bind(socket: &mut Socket, role: Role, pinned: Option<&str>) -> Result<String> {
    let peer = status(socket, false, false).await?;
    if pinned.is_some_and(|key| key != peer.public_key) {
        return Err(Failure::Mismatch);
    }
    let id = peer.pairing_id.clone();
    // Host confirms first. Both clients receive both transitions, in order.
    for turn in [Role::Host, Role::Mobile] {
        if turn == role {
            send(
                socket,
                Request::PairConfirm {
                    pairing_id: id.clone(),
                },
            )
            .await?;
        }
        let next = status(
            socket,
            role == Role::Host || turn == Role::Mobile,
            turn == Role::Mobile,
        )
        .await?;
        if next.pairing_id != id
            || next.peer_id != peer.peer_id
            || next.public_key != peer.public_key
        {
            return Err(Failure::Mismatch);
        }
    }
    splice(socket, id).await
}

async fn splice(socket: &mut Socket, id: String) -> Result<String> {
    send(
        socket,
        Request::Splice {
            pairing_id: id.clone(),
        },
    )
    .await?;
    // The first side to bind receives offline, then online. The second only sees online.
    for _ in 0..2 {
        match read(socket).await? {
            Response::SpliceStatus { pairing_id, online } if pairing_id == id => {
                if online {
                    return Ok(id);
                }
            }
            _ => return Err(Failure::Protocol),
        }
    }
    Err(Failure::Transport)
}

// Each peer checks its own fresh challenge, not just a successful send().
async fn exchange(socket: &mut Socket, role: Role, pairing_id: String) -> Result<()> {
    let (ours, theirs) = if role == Role::Host {
        (b"H1", b"M1")
    } else {
        (b"M1", b"H1")
    };
    let data = Data {
        pairing_id,
        payload: sample(ours)?,
        droppable: None,
    };
    send(socket, Request::Data(data.clone())).await?;
    let Response::Data(peer) = read(socket).await? else {
        return Err(Failure::Mismatch);
    };
    if peer.pairing_id != data.pairing_id
        || peer.droppable.is_some()
        || !marked(&peer.payload, theirs)
    {
        return Err(Failure::Mismatch);
    }
    send(socket, Request::Data(peer)).await?;
    if read(socket).await? != Response::Data(data) {
        return Err(Failure::Mismatch);
    }
    Ok(())
}

async fn revoke(socket: &mut Socket) {
    let _ = timeout(
        Duration::from_secs(1),
        send(socket, Request::DeviceRevoke {}),
    )
    .await;
}

/// Run the desktop side. The invitation is single-use and only valid during this call.
pub async fn host(
    input: &str,
    ready: impl FnOnce(String),
    cancel: oneshot::Receiver<()>,
) -> Result<()> {
    let url = endpoint(input)?;
    let mut socket = None;
    let test = async {
        let (ws, key, code) = timeout(Duration::from_secs(15), async {
            let ws = socket.insert(connect(&url).await?);
            let key = register(ws, Role::Host).await?;
            send(ws, Request::PairRegister {}).await?;
            let Response::PairCode { code, .. } = read(ws).await? else {
                return Err(Failure::Protocol);
            };
            Ok((ws, key, code))
        })
        .await
        .map_err(|_| Failure::Timeout)??;
        let ticket = format!("test1:{key}:{code}");
        invitation(&ticket)?;
        ready(ticket);
        timeout(Duration::from_secs(300), async {
            let id = bind(ws, Role::Host, None).await?;
            exchange(ws, Role::Host, id).await
        })
        .await
        .map_err(|_| Failure::Timeout)?
    };
    let result = tokio::select! { _ = cancel => Err(Failure::Cancelled), result = test => result };
    if let Some(ws) = &mut socket {
        revoke(ws).await;
    }
    result
}

/// With no ticket, run the same host in-process for the original single-device smoke test.
pub async fn run(
    input: &str,
    ticket: Option<&str>,
    mut passed: impl FnMut(Duration),
    cancel: oneshot::Receiver<()>,
) -> Result<()> {
    let url = endpoint(input)?;
    if let Some(text) = ticket {
        invitation(text)?;
    }
    let mut socket = None;
    let (tx, rx) = oneshot::channel::<String>();
    let (stop, stopped) = oneshot::channel();
    let mut stop = Some(stop);
    let mobile = async {
        let client = async {
            let start = Instant::now();
            let ws = socket.insert(connect(&url).await?);
            passed(start.elapsed());
            let start = Instant::now();
            register(ws, Role::Mobile).await?;
            passed(start.elapsed());
            let start = Instant::now();
            let local;
            let text = match ticket {
                Some(text) => text,
                None => {
                    local = rx.await.map_err(|_| Failure::Transport)?;
                    &local
                }
            };
            let (key, code) = invitation(text)?;
            send(ws, Request::PairClaim { code: code.into() }).await?;
            let id = bind(ws, Role::Mobile, Some(key)).await?;
            passed(start.elapsed());
            let start = Instant::now();
            exchange(ws, Role::Mobile, id).await?;
            passed(start.elapsed());
            Ok(())
        };
        let result = tokio::select! {
            _ = cancel => Err(Failure::Cancelled),
            result = timeout(Duration::from_secs(15), client) => result.unwrap_or(Err(Failure::Timeout)),
        };
        if result.is_err()
            && let Some(sender) = stop.take()
        {
            let _ = sender.send(());
        }
        if let Some(ws) = &mut socket {
            revoke(ws).await;
        }
        result
    };
    if ticket.is_some() {
        return mobile.await;
    }
    let local = host(
        &url,
        |ticket| {
            let _ = tx.send(ticket);
        },
        stopped,
    );
    let (result, other) = tokio::join!(mobile, local);
    result.and(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_relay_addresses_without_allowing_url_secrets_or_remote_plaintext() {
        for valid in [
            DEFAULT_URL,
            "ws://[::1]:8080/v1/ws",
            "ws://10.0.2.2:8080/v1/ws",
        ] {
            assert_eq!(endpoint(valid).unwrap(), valid);
        }
        assert_eq!(
            endpoint(" wss://relay.example.com ").unwrap(),
            "wss://relay.example.com/v1/ws"
        );
        for invalid in [
            "",
            "ws://relay.example.com",
            "http://localhost",
            "wss://user:secret@host",
            "wss://host/?token=test",
            "wss://host/#test",
            "wss://host/healthz",
        ] {
            assert_eq!(endpoint(invalid), Err(Failure::Address));
        }
    }

    #[test]
    fn refuses_real_or_malformed_invitations() {
        let key = sample(MARKER).unwrap();
        assert!(invitation(&format!("test1:{key}:abc.def")).is_ok());
        assert!(invitation("abc.def").is_err());
        assert!(invitation(&format!("test1:{}:abc.def", sample(b"other").unwrap())).is_err());
        assert!(invitation(&format!("test1:{key}:")).is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn wrong_packet_cannot_pass_the_round_trip() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v1/ws", listener.local_addr().unwrap());
        let server = async {
            let (peer, _) = listener.accept().await.unwrap();
            let mut peer = tokio_tungstenite::accept_async(peer).await.unwrap();
            let _ = peer.next().await;
            peer.send(Message::Text(
                r#"{"v":1,"type":"data","pairing_id":"test","payload":"eA"}"#.into(),
            ))
            .await
            .unwrap();
        };
        let client = async {
            let mut mobile = connect(&url).await.unwrap();
            exchange(&mut mobile, Role::Mobile, "test".into()).await
        };
        let (_, result) = tokio::join!(server, client);
        assert_eq!(result, Err(Failure::Mismatch));
    }
}
