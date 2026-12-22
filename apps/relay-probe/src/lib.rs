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

/// Hosted official relay, built in as the default for desktop and phone clients.
pub const OFFICIAL_URL: &str = "wss://agent-relay.isaced.com/v1/ws";
/// Loopback relay for simulators and local development scripts.
pub const LOCAL_URL: &str = if cfg!(target_os = "android") {
    "ws://10.0.2.2:8080/v1/ws"
} else {
    "ws://127.0.0.1:8080/v1/ws"
};

/// The initial relay address: `NSH_RELAY_URL` when valid, local loopback on the
/// iOS simulator development host, and the official relay everywhere else.
pub fn default_url() -> String {
    if let Ok(value) = std::env::var("NSH_RELAY_URL")
        && let Ok(url) = endpoint(&value)
    {
        return url;
    }
    #[cfg(all(target_os = "ios", target_env = "sim"))]
    {
        LOCAL_URL.to_owned()
    }
    #[cfg(not(all(target_os = "ios", target_env = "sim")))]
    {
        OFFICIAL_URL.to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// URL scheme the mobile app claims so the system camera can open a pairing link.
pub const LINK_SCHEME: &str = "nativeagent";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairLink {
    pub relay: String,
    pub ticket: String,
}

fn valid_ticket(ticket: &str) -> bool {
    sessions::is_session_invitation(ticket) || invitation(ticket).is_ok()
}

/// Local format check for a disposable diagnostic invitation (`test1:…`).
pub fn is_test_invitation(raw: &str) -> bool {
    invitation(raw).is_ok()
}

/// Builds the QR payload that carries both the relay address and the one-time invitation.
pub fn pair_link(relay: &str, ticket: &str) -> Option<String> {
    let relay = endpoint(relay).ok()?;
    let ticket = ticket.trim();
    if !valid_ticket(ticket) {
        return None;
    }
    let mut url = Url::parse("nativeagent://pair").ok()?;
    url.query_pairs_mut()
        .append_pair("v", "1")
        .append_pair("relay", &relay)
        .append_pair("ticket", ticket);
    Some(url.into())
}

/// Parses a scanned pairing link, rejecting anything but our scheme, version and validated parts.
pub fn parse_pair_link(raw: &str) -> Option<PairLink> {
    let url = Url::parse(raw.trim()).ok()?;
    if url.scheme() != LINK_SCHEME
        || url.host_str() != Some("pair")
        || !matches!(url.path(), "" | "/")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let mut version = None;
    let mut relay = None;
    let mut ticket = None;
    for (key, value) in url.query_pairs() {
        let slot = match key.as_ref() {
            "v" if version.is_none() => &mut version,
            "relay" if relay.is_none() => &mut relay,
            "ticket" if ticket.is_none() => &mut ticket,
            _ => return None,
        };
        *slot = Some(value.into_owned());
    }
    if version.as_deref() != Some("1") {
        return None;
    }
    let relay = endpoint(&relay?).ok()?;
    let ticket = ticket?;
    if !valid_ticket(&ticket) {
        return None;
    }
    Some(PairLink { relay, ticket })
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
            } => Err(Failure::PeerOffline),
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
    Err(Failure::PeerOffline)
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
            OFFICIAL_URL,
            LOCAL_URL,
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
    fn official_relay_is_the_default_address() {
        if std::env::var_os("NSH_RELAY_URL").is_none() {
            assert_eq!(default_url(), OFFICIAL_URL);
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

    fn session_ticket() -> String {
        format!(
            "chat1:host_01:{}:abc.def:{}",
            sample(b"K").unwrap(),
            sample(b"S").unwrap()
        )
    }

    #[test]
    fn pairing_links_bind_the_relay_and_ticket_and_reject_other_inputs() {
        let ticket = session_ticket();
        let link = pair_link("wss://relay.example.com/", &ticket).unwrap();
        assert!(link.starts_with("nativeagent://pair?"));
        assert_eq!(
            parse_pair_link(&link),
            Some(PairLink {
                relay: "wss://relay.example.com/v1/ws".into(),
                ticket: ticket.clone(),
            })
        );

        let key = sample(MARKER).unwrap();
        let diagnostic = format!("test1:{key}:abc.def");
        let diag_link = pair_link("ws://127.0.0.1:8080", &diagnostic).unwrap();
        assert_eq!(
            parse_pair_link(&diag_link),
            Some(PairLink {
                relay: "ws://127.0.0.1:8080/v1/ws".into(),
                ticket: diagnostic,
            })
        );

        assert!(pair_link("wss://user:secret@relay.example.com/v1/ws", &ticket).is_none());
        assert!(pair_link("wss://relay.example.com/v1/ws", "not-a-ticket").is_none());
        for bad in [
            "https://relay.example.com/v1/ws",
            "nativeagent://elsewhere?v=1&relay=wss://relay.example.com/v1/ws&ticket=x",
            "nativeagent://pair?v=2&relay=wss://relay.example.com/v1/ws&ticket=x",
            "nativeagent://pair?v=1&relay=wss://relay.example.com/v1/ws",
            "nativeagent://pair?v=1&relay=ws://relay.example.com/v1/ws&ticket=x",
            "nativeagent://pair?v=1&relay=wss://relay.example.com/v1/ws&ticket=x&extra=1",
            "nativeagent://pair?v=1&relay=wss://relay.example.com/v1/ws&ticket=x#frag",
        ] {
            assert!(parse_pair_link(bad).is_none(), "accepted {bad}");
        }
        let bad_ticket = link.replace("chat1", "other");
        assert!(parse_pair_link(&bad_ticket).is_none());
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
