//! Opt-in LAN direct listener, mDNS advertisement and direct session handoff.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use peno_link::discovery::Advertisement;
use peno_link::link::{
    DirectClientFrame, DirectHostFrame, DirectMode, ErrorCode, decode_key, valid_id,
};
use peno_link::transport::direct::Connection;
use peno_link::{Credentials, Failure, Host, Identity, Offer, endpoint, session};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::timeout;

use crate::state::LinkRecord;
use crate::state::snapshot::StateSnapshot;

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const PAIR_CONFIRM_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_HANDSHAKES_PER_IP: usize = 4;
const MAX_HANDSHAKES_TOTAL: usize = 32;
const MAX_OFFER_ATTEMPTS: u32 = 5;
const LAN_PORT_ENV: &str = "NSH_PENO_DIRECT_PORT";

pub fn configured_port() -> u16 {
    std::env::var(LAN_PORT_ENV)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(peno_link::DIRECT_PORT)
}

#[allow(clippy::large_enum_variant)]
pub enum DirectEvent {
    Verify {
        pairing_id: String,
        code: String,
        reply: oneshot::Sender<bool>,
    },
    Paired {
        pairing_id: String,
        link: Box<Host>,
        credentials: Credentials,
    },
    PairFailed {
        pairing_id: String,
        failure: Failure,
    },
    Resumed {
        pairing_id: String,
        link: Box<Host>,
    },
    Disabled,
}

struct PendingOffer {
    offer: Offer,
    direct: Vec<String>,
    attempts: u32,
}

#[derive(Clone)]
struct DirectPairing {
    phone_id: String,
    phone_key: String,
    secret: String,
}

struct HubState {
    pending: HashMap<String, PendingOffer>,
    pairings: HashMap<String, DirectPairing>,
    urls: Vec<String>,
    handshakes_by_ip: HashMap<IpAddr, usize>,
    handshakes_total: usize,
}

#[derive(Clone)]
pub struct DirectHub {
    identity: Arc<Mutex<Identity>>,
    state: Arc<Mutex<HubState>>,
    events: mpsc::UnboundedSender<DirectEvent>,
    urls_changed: Arc<Notify>,
}

impl DirectHub {
    pub fn new(
        identity: Identity,
        links: &[LinkRecord],
        events: mpsc::UnboundedSender<DirectEvent>,
    ) -> Self {
        let mut pairings = HashMap::new();
        for link in links {
            let credentials = &link.credentials;
            pairings.insert(
                credentials.pairing_id.clone(),
                DirectPairing {
                    phone_id: credentials.peer_id.clone(),
                    phone_key: credentials.peer_key.clone(),
                    secret: credentials.secret.clone(),
                },
            );
        }
        Self {
            identity: Arc::new(Mutex::new(identity)),
            state: Arc::new(Mutex::new(HubState {
                pending: HashMap::new(),
                pairings,
                urls: Vec::new(),
                handshakes_by_ip: HashMap::new(),
                handshakes_total: 0,
            })),
            events,
            urls_changed: Arc::new(Notify::new()),
        }
    }

    pub fn identity(&self) -> Identity {
        self.identity
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn set_identity(&self, identity: Identity) {
        *self
            .identity
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = identity;
    }

    pub fn add_pending(&self, offer: Offer, direct: Vec<String>) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending
            .insert(
                offer.pairing_id.clone(),
                PendingOffer {
                    offer,
                    direct,
                    attempts: 0,
                },
            );
    }

    pub fn remove_pending(&self, pairing_id: &str) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending
            .remove(pairing_id);
    }

    pub fn add_pairing(&self, pairing_id: &str, phone_id: &str, phone_key: &str, secret: &str) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pairings
            .insert(
                pairing_id.to_owned(),
                DirectPairing {
                    phone_id: phone_id.to_owned(),
                    phone_key: phone_key.to_owned(),
                    secret: secret.to_owned(),
                },
            );
    }

    pub fn remove_pairing(&self, pairing_id: &str) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pairings
            .remove(pairing_id);
    }

    pub fn urls(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .urls
            .clone()
    }

    fn set_urls(&self, urls: Vec<String>) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .urls = urls;
        self.urls_changed.notify_waiters();
    }

    pub async fn await_urls(&self, desired: bool, max: Duration) -> Vec<String> {
        if !desired {
            return Vec::new();
        }
        let urls = self.urls();
        if !urls.is_empty() {
            return urls;
        }
        let notified = self.urls_changed.notified();
        tokio::pin!(notified);
        let urls = self.urls();
        if !urls.is_empty() {
            return urls;
        }
        let _ = timeout(max, notified).await;
        self.urls()
    }

    fn acquire_handshake(self: &Arc<Self>, ip: IpAddr) -> Option<HandshakeSlot> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.handshakes_total >= MAX_HANDSHAKES_TOTAL {
            return None;
        }
        let per_ip = state.handshakes_by_ip.get(&ip).copied().unwrap_or(0);
        if per_ip >= MAX_HANDSHAKES_PER_IP {
            return None;
        }
        state.handshakes_total += 1;
        *state.handshakes_by_ip.entry(ip).or_insert(0) += 1;
        drop(state);
        Some(HandshakeSlot {
            hub: Arc::clone(self),
            ip,
        })
    }

    fn release_handshake(&self, ip: IpAddr) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.handshakes_total = state.handshakes_total.saturating_sub(1);
        if let Some(count) = state.handshakes_by_ip.get_mut(&ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.handshakes_by_ip.remove(&ip);
            }
        }
    }
}

struct HandshakeSlot {
    hub: Arc<DirectHub>,
    ip: IpAddr,
}

impl Drop for HandshakeSlot {
    fn drop(&mut self) {
        self.hub.release_handshake(self.ip);
    }
}

struct BoundLan {
    port: u16,
    urls: Vec<String>,
    stop: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
    advertisement: Option<Advertisement>,
}

async fn bind_listeners(port: u16) -> std::io::Result<(TcpListener, Option<TcpListener>, u16)> {
    match TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port)).await {
        Ok(v6) => {
            let actual = v6.local_addr()?.port();
            let v4 = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), actual))
                .await
                .ok();
            Ok((v6, v4, actual))
        }
        Err(_) => {
            let v4 =
                TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)).await?;
            let actual = v4.local_addr()?.port();
            Ok((v4, None, actual))
        }
    }
}

async fn accept_one(
    primary: &TcpListener,
    secondary: &Option<TcpListener>,
) -> std::io::Result<(TcpStream, SocketAddr)> {
    match secondary {
        Some(secondary) => {
            tokio::select! {
                accepted = primary.accept() => accepted,
                accepted = secondary.accept() => accepted,
            }
        }
        None => primary.accept().await,
    }
}

impl BoundLan {
    async fn start(hub: DirectHub, port: u16, host_name: &str) -> std::io::Result<Self> {
        let (listener, secondary, actual_port) = bind_listeners(port).await?;
        let urls = endpoint::local_direct_urls(actual_port);
        let device_id = hub.identity().device_id;
        let advertisement = match Advertisement::start(&device_id, actual_port, host_name) {
            Ok(ad) => Some(ad),
            Err(error) => {
                log::warn!("peno-daemon: mDNS advertisement unavailable: {error:?}");
                None
            }
        };
        let (stop_tx, mut stop_rx) = oneshot::channel();
        let shared = Arc::new(hub);
        let accept_hub = Arc::clone(&shared);
        let task = tokio::spawn(async move {
            let mut handlers = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    _ = &mut stop_rx => break,
                    _ = handlers.join_next(), if !handlers.is_empty() => {}
                    accepted = accept_one(&listener, &secondary) => {
                        let (stream, address) = match accepted {
                            Ok(value) => value,
                            Err(error) => {
                                log::debug!("peno-daemon: LAN accept failed: {error}");
                                tokio::time::sleep(Duration::from_millis(50)).await;
                                continue;
                            }
                        };
                        let ip = address.ip().to_canonical();
                        if !endpoint::peer_allowed(ip) {
                            continue;
                        }
                        let Some(slot) = accept_hub.acquire_handshake(ip) else {
                            continue;
                        };
                        let hub = Arc::clone(&accept_hub);
                        handlers.spawn(async move {
                            let _slot = slot;
                            handle_connection(hub, stream, address).await;
                        });
                    }
                }
            }
            handlers.abort_all();
            while handlers.join_next().await.is_some() {}
        });
        Ok(Self {
            port: actual_port,
            urls,
            stop: Some(stop_tx),
            task: Some(task),
            advertisement,
        })
    }

    async fn shutdown(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = timeout(Duration::from_secs(1), task).await;
        }
        self.advertisement.take();
    }
}

impl Drop for BoundLan {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub fn spawn_lan_manager(
    hub: DirectHub,
    port: u16,
    mut snapshots: watch::Receiver<Option<Arc<StateSnapshot>>>,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut lan: Option<BoundLan> = None;
        loop {
            let desired = match snapshots.wait_for(|snapshot| snapshot.is_some()).await {
                Ok(snapshot) => snapshot.as_ref().is_some_and(|state| state.lan_access),
                Err(_) => break,
            };
            if desired && lan.is_none() {
                let host = host_name(&hub.identity().device_id);
                match BoundLan::start(hub.clone(), port, &host).await {
                    Ok(bound) => {
                        hub.set_urls(bound.urls.clone());
                        log::info!(
                            "peno-daemon: LAN direct listener ready on port {} ({})",
                            bound.port,
                            bound.urls.join(", ")
                        );
                        lan = Some(bound);
                    }
                    Err(error) => {
                        log::warn!("peno-daemon: cannot bind LAN direct listener: {error}");
                        hub.set_urls(Vec::new());
                    }
                }
            } else if !desired && lan.is_some() {
                if let Some(bound) = lan.take() {
                    bound.shutdown().await;
                }
                hub.set_urls(Vec::new());
                let _ = hub.events.send(DirectEvent::Disabled);
            }
            tokio::select! {
                changed = snapshots.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
        if let Some(bound) = lan.take() {
            bound.shutdown().await;
        }
        hub.set_urls(Vec::new());
    })
}

fn host_name(host_id: &str) -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("Peno {}", &host_id[..host_id.len().min(8)]))
}

async fn send_error(conn: &mut Connection, error: ErrorCode) {
    let _ = timeout(
        Duration::from_secs(1),
        conn.send_host(DirectHostFrame::Error { error }),
    )
    .await;
    conn.close().await;
}

async fn handle_connection(hub: Arc<DirectHub>, stream: TcpStream, _address: SocketAddr) {
    let mut conn = match timeout(HANDSHAKE_TIMEOUT, Connection::accept(stream)).await {
        Ok(Ok(conn)) => conn,
        _ => return,
    };
    let hello = match timeout(HELLO_TIMEOUT, conn.recv_client()).await {
        Ok(Ok(DirectClientFrame::Hello {
            host_id,
            pairing_id,
            mode,
        })) => (host_id, pairing_id, mode),
        Ok(Ok(_)) => {
            send_error(&mut conn, ErrorCode::BadFrame).await;
            return;
        }
        Ok(Err(_)) | Err(_) => return,
    };
    let (host_id, pairing_id, mode) = hello;
    if host_id != hub.identity().device_id || !valid_id(&pairing_id) {
        send_error(&mut conn, ErrorCode::InvalidPairing).await;
        return;
    }
    match mode {
        DirectMode::Pair => handle_pair(hub, conn, pairing_id).await,
        DirectMode::Resume => handle_resume(hub, conn, pairing_id).await,
    }
}

async fn handle_pair(hub: Arc<DirectHub>, mut conn: Connection, pairing_id: String) {
    if !hub.has_pending(&pairing_id) {
        send_error(&mut conn, ErrorCode::InvalidPairing).await;
        return;
    }
    let host_identity = hub.identity();
    let hello = DirectHostFrame::Hello {
        host_id: host_identity.device_id.clone(),
        pairing_id: pairing_id.clone(),
        mode: DirectMode::Pair,
    };
    if timeout(HELLO_TIMEOUT, conn.send_host(hello)).await.is_err() {
        return;
    }
    let claim = match timeout(HELLO_TIMEOUT, conn.recv_client()).await {
        Ok(Ok(DirectClientFrame::PairClaim {
            code,
            phone_id,
            public_key,
        })) => (code, phone_id, public_key),
        Ok(Ok(_)) => {
            send_error(&mut conn, ErrorCode::BadFrame).await;
            return;
        }
        Ok(Err(error)) => {
            let code = match error {
                Failure::Invitation => ErrorCode::InvalidCode,
                Failure::RateLimited => ErrorCode::RateLimited,
                _ => ErrorCode::BadFrame,
            };
            send_error(&mut conn, code).await;
            return;
        }
        Err(_) => return,
    };
    let (code, phone_id, public_key) = claim;
    if !valid_id(&phone_id) || decode_key(&public_key).is_none() {
        send_error(&mut conn, ErrorCode::BadFrame).await;
        return;
    }
    let claim = match hub.take_claim(&pairing_id, &code) {
        Ok(claim) => claim,
        Err(code) => {
            if code == ErrorCode::RateLimited {
                let _ = hub.events.send(DirectEvent::PairFailed {
                    pairing_id: pairing_id.clone(),
                    failure: Failure::RateLimited,
                });
            }
            send_error(&mut conn, code).await;
            return;
        }
    };
    let responder = match timeout(
        HANDSHAKE_TIMEOUT,
        session::direct_server_handshake(
            conn,
            &host_identity,
            &pairing_id,
            &phone_id,
            &public_key,
            &claim.secret,
        ),
    )
    .await
    {
        Ok(Ok(responder)) => responder,
        Ok(Err(_)) | Err(_) => {
            let _ = hub.events.send(DirectEvent::PairFailed {
                pairing_id,
                failure: Failure::Transport,
            });
            return;
        }
    };
    let Some(code) = responder.sas() else {
        let _ = responder.finish(false).await;
        let _ = hub.events.send(DirectEvent::PairFailed {
            pairing_id,
            failure: Failure::Protocol,
        });
        return;
    };
    let (reply_tx, reply_rx) = oneshot::channel();
    if hub
        .events
        .send(DirectEvent::Verify {
            pairing_id: pairing_id.clone(),
            code,
            reply: reply_tx,
        })
        .is_err()
    {
        let _ = responder.finish(false).await;
        return;
    }
    let approved = match timeout(PAIR_CONFIRM_TIMEOUT, reply_rx).await {
        Ok(Ok(approved)) => approved,
        _ => false,
    };
    let link = match responder.finish(approved).await {
        Ok(link) => link,
        Err(_) => {
            let _ = hub.events.send(DirectEvent::PairFailed {
                pairing_id,
                failure: if approved {
                    Failure::Transport
                } else {
                    Failure::Cancelled
                },
            });
            return;
        }
    };
    hub.add_pairing(&pairing_id, &phone_id, &public_key, &claim.secret);
    let credentials = Credentials {
        url: String::new(),
        device_id: host_identity.device_id.clone(),
        token: String::new(),
        private_key: host_identity.private_key.clone(),
        public_key: host_identity.public_key.clone(),
        pairing_id: pairing_id.clone(),
        peer_id: phone_id,
        peer_key: public_key,
        secret: claim.secret,
        direct: claim.direct,
        last_direct: None,
    };
    let _ = hub.events.send(DirectEvent::Paired {
        pairing_id,
        link: Box::new(link),
        credentials,
    });
}

async fn handle_resume(hub: Arc<DirectHub>, mut conn: Connection, pairing_id: String) {
    let Some(pairing) = hub.pairing(&pairing_id) else {
        send_error(&mut conn, ErrorCode::InvalidPairing).await;
        return;
    };
    let host_identity = hub.identity();
    let hello = DirectHostFrame::Hello {
        host_id: host_identity.device_id.clone(),
        pairing_id: pairing_id.clone(),
        mode: DirectMode::Resume,
    };
    if timeout(HELLO_TIMEOUT, conn.send_host(hello)).await.is_err() {
        return;
    }
    let responder = match timeout(
        HANDSHAKE_TIMEOUT,
        session::direct_server_handshake(
            conn,
            &host_identity,
            &pairing_id,
            &pairing.phone_id,
            &pairing.phone_key,
            &pairing.secret,
        ),
    )
    .await
    {
        Ok(Ok(responder)) => responder,
        Ok(Err(_)) | Err(_) => return,
    };
    let Ok(link) = responder.finish(true).await else {
        return;
    };
    let _ = hub.events.send(DirectEvent::Resumed {
        pairing_id,
        link: Box::new(link),
    });
}

impl DirectHub {
    fn has_pending(&self, pairing_id: &str) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending
            .contains_key(pairing_id)
    }

    fn pairing(&self, pairing_id: &str) -> Option<DirectPairing> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pairings
            .get(pairing_id)
            .cloned()
    }

    fn take_claim(&self, pairing_id: &str, code: &str) -> Result<OfferClaim, ErrorCode> {
        let now = now_secs();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let Some(pending) = state.pending.get_mut(pairing_id) else {
            return Err(ErrorCode::InvalidPairing);
        };
        if now >= pending.offer.expires_at {
            state.pending.remove(pairing_id);
            return Err(ErrorCode::InvalidPairing);
        }
        if pending.attempts >= MAX_OFFER_ATTEMPTS {
            state.pending.remove(pairing_id);
            return Err(ErrorCode::RateLimited);
        }
        if !codes_equal(&pending.offer.code, code) {
            pending.attempts += 1;
            let exhausted = pending.attempts >= MAX_OFFER_ATTEMPTS;
            if exhausted {
                state.pending.remove(pairing_id);
            }
            return Err(if exhausted {
                ErrorCode::RateLimited
            } else {
                ErrorCode::InvalidCode
            });
        }
        let Some(pending) = state.pending.remove(pairing_id) else {
            return Err(ErrorCode::InvalidPairing);
        };
        Ok(OfferClaim {
            secret: pending.offer.secret,
            direct: pending.direct,
        })
    }
}

struct OfferClaim {
    secret: String,
    direct: Vec<String>,
}

fn codes_equal(expected: &str, provided: &str) -> bool {
    let expected = expected.as_bytes();
    let provided = provided.as_bytes();
    if expected.len() != provided.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in expected.iter().zip(provided) {
        diff |= left ^ right;
    }
    diff == 0
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_claims_are_single_use_and_rate_limited() {
        let identity = Identity::generate().unwrap();
        let (events, _rx) = mpsc::unbounded_channel();
        let hub = DirectHub::new(identity, &[], events);
        let offer = Offer::new().unwrap();
        let pairing_id = offer.pairing_id.clone();
        hub.add_pending(offer, vec!["ws://127.0.0.1:6769/v2/link".into()]);
        for attempt in 1..MAX_OFFER_ATTEMPTS {
            assert!(matches!(
                hub.take_claim(&pairing_id, "wrong"),
                Err(ErrorCode::InvalidCode)
            ));
            assert!(hub.has_pending(&pairing_id));
            let _ = attempt;
        }
        assert!(matches!(
            hub.take_claim(&pairing_id, "wrong"),
            Err(ErrorCode::RateLimited)
        ));
        assert!(!hub.has_pending(&pairing_id));

        let offer = Offer::new().unwrap();
        let pairing_id = offer.pairing_id.clone();
        let claim_code = offer.code.clone();
        hub.add_pending(offer, Vec::new());
        let claim = hub.take_claim(&pairing_id, &claim_code).unwrap();
        assert_eq!(claim.secret.len(), 43);
        assert!(hub.take_claim(&pairing_id, &claim_code).is_err());
    }
}
