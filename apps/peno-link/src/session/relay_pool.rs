use super::*;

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

pub(super) struct SharedRelayInner {
    url: String,
    token: String,
    push: bool,
    pub(super) out: mpsc::Sender<Request>,
    revocations: broadcast::Sender<String>,
    routes: StdMutex<HashMap<String, (u64, RouteSender)>>,
    unpair_requests: StdMutex<HashMap<String, usize>>,
    waiter: StdMutex<Option<Waiter>>,
    control: AsyncMutex<()>,
    alive: AtomicBool,
    next_route: AtomicU64,
}

/// One authenticated host relay socket shared by every pairing on that relay.
#[derive(Clone)]
pub struct SharedRelay {
    pub(super) inner: Arc<SharedRelayInner>,
}

pub struct RelayRoute {
    relay: SharedRelay,
    pairing_id: String,
    id: u64,
    pub(super) rx: mpsc::Receiver<Result<Response, Failure>>,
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
    pub(super) async fn recv(&mut self) -> Result<Response, Failure> {
        match self.rx.recv().await {
            Some(Ok(response)) => Ok(response),
            Some(Err(error)) => Err(error),
            None => Err(Failure::Transport),
        }
    }
}

impl SharedRelayInner {
    fn record_unpair(&self, pairing_id: &str) {
        let mut requests = self
            .unpair_requests
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *requests.entry(pairing_id.to_owned()).or_insert(0) += 1;
    }

    fn clear_unpair(&self, pairing_id: &str) {
        let mut requests = self
            .unpair_requests
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(count) = requests.get_mut(pairing_id) else {
            return;
        };
        if *count <= 1 {
            requests.remove(pairing_id);
        } else {
            *count -= 1;
        }
    }

    fn consume_unpair_ack(&self, pairing_id: &str) -> bool {
        let mut requests = self
            .unpair_requests
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(count) = requests.get_mut(pairing_id) else {
            return false;
        };
        if *count <= 1 {
            requests.remove(pairing_id);
        } else {
            *count -= 1;
        }
        true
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

    pub(super) fn route(&self, pairing_id: &str) -> RelayRoute {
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

    pub(super) async fn send_frame(&self, frame: Request) -> Result<(), Failure> {
        if !self.is_alive() {
            return Err(Failure::Transport);
        }
        let unpairing = match &frame {
            Request::Unpair { pairing_id } => Some(pairing_id.clone()),
            _ => None,
        };
        if let Some(pairing_id) = &unpairing {
            self.inner.record_unpair(pairing_id);
        }
        let sent = timeout(SETUP, self.inner.out.send(frame))
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Transport);
        if sent.is_err()
            && let Some(pairing_id) = unpairing
        {
            self.inner.clear_unpair(&pairing_id);
        }
        sent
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

    pub(super) async fn push_request(&self, pairing_id: &str) -> Result<bool, Failure> {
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
        self.inner.record_unpair(pairing_id);
        let _ = self
            .request(
                Request::Unpair {
                    pairing_id: pairing_id.to_owned(),
                },
                WaiterKind::Unpaired,
                Some(pairing_id),
            )
            .await;
        self.inner.clear_unpair(pairing_id);
    }

    pub(super) async fn offer_register(&self, offer: &Offer) -> Result<(), Failure> {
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

pub(super) fn dispatch_relay_response(inner: &SharedRelayInner, response: Response) {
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
    match &response {
        Response::Unpaired { pairing_id } => {
            // A response to our own unpair request is not a remote revocation.
            // In particular, cancelling the relay offer after a direct pairing
            // must not revoke the newly created direct link with the same id.
            if !inner.consume_unpair_ack(pairing_id) {
                let _ = inner.revocations.send(pairing_id.clone());
            }
        }
        Response::Error {
            pairing_id: Some(pairing_id),
            ..
        } => inner.clear_unpair(pairing_id),
        _ => {}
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
        inner
            .unpair_requests
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}

pub(super) fn start_shared_relay(
    url: String,
    token: String,
    push: bool,
    socket: Socket,
) -> SharedRelay {
    let (out, out_rx) = mpsc::channel(OUTBOUND_QUEUE_CAPACITY);
    let (revocations, _) = broadcast::channel(64);
    let inner = Arc::new(SharedRelayInner {
        url,
        token,
        push,
        out,
        revocations,
        routes: StdMutex::new(HashMap::new()),
        unpair_requests: StdMutex::new(HashMap::new()),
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

pub(super) struct Auth {
    pub(super) socket: Socket,
    pub(super) token: String,
    pub(super) push: bool,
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

pub(super) async fn authenticate(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::ErrorCode;

    fn test_relay() -> (SharedRelay, mpsc::Receiver<Request>) {
        let (out, out_rx) = mpsc::channel(8);
        let (revocations, _) = broadcast::channel(8);
        let inner = Arc::new(SharedRelayInner {
            url: "ws://127.0.0.1:1/v2/ws".into(),
            token: "token".into(),
            push: false,
            out,
            revocations,
            routes: StdMutex::new(HashMap::new()),
            unpair_requests: StdMutex::new(HashMap::new()),
            waiter: StdMutex::new(None),
            control: AsyncMutex::new(()),
            alive: AtomicBool::new(true),
            next_route: AtomicU64::new(1),
        });
        (SharedRelay { inner }, out_rx)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn own_unpair_ack_does_not_revoke_but_remote_unpair_does() {
        let (relay, _out_rx) = test_relay();
        let mut revocations = relay.subscribe_revocations();
        relay
            .send_frame(Request::Unpair {
                pairing_id: "pair_1".into(),
            })
            .await
            .unwrap();

        dispatch_relay_response(
            &relay.inner,
            Response::Unpaired {
                pairing_id: "pair_1".into(),
            },
        );
        assert!(revocations.try_recv().is_err());

        // Entries are consumed once, so a later remote notification still revokes.
        dispatch_relay_response(
            &relay.inner,
            Response::Unpaired {
                pairing_id: "pair_1".into(),
            },
        );
        assert_eq!(revocations.try_recv().unwrap(), "pair_1");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn own_unpair_error_clears_pending_ack() {
        let (relay, _out_rx) = test_relay();
        let mut revocations = relay.subscribe_revocations();
        relay
            .send_frame(Request::Unpair {
                pairing_id: "pair_1".into(),
            })
            .await
            .unwrap();

        dispatch_relay_response(
            &relay.inner,
            Response::Error {
                error: ErrorCode::InvalidPairing,
                pairing_id: Some("pair_1".into()),
            },
        );
        dispatch_relay_response(
            &relay.inner,
            Response::Unpaired {
                pairing_id: "pair_1".into(),
            },
        );
        assert_eq!(revocations.try_recv().unwrap(), "pair_1");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn overlapping_requested_and_queued_unpairs_stay_suppressed() {
        let (relay, mut out_rx) = test_relay();
        let mut revocations = relay.subscribe_revocations();
        let requested = {
            let relay = relay.clone();
            tokio::spawn(async move {
                relay.unpair("pair_1").await;
            })
        };
        relay
            .send_frame(Request::Unpair {
                pairing_id: "pair_1".into(),
            })
            .await
            .unwrap();
        for _ in 0..2 {
            let request = timeout(Duration::from_secs(1), out_rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(matches!(request, Request::Unpair { .. }));
        }
        for _ in 0..2 {
            dispatch_relay_response(
                &relay.inner,
                Response::Unpaired {
                    pairing_id: "pair_1".into(),
                },
            );
        }
        requested.await.unwrap();
        assert!(revocations.try_recv().is_err());
        dispatch_relay_response(
            &relay.inner,
            Response::Unpaired {
                pairing_id: "pair_1".into(),
            },
        );
        assert_eq!(revocations.try_recv().unwrap(), "pair_1");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn overlapping_own_unpairs_consume_both_acknowledgements() {
        let (relay, _out_rx) = test_relay();
        let mut revocations = relay.subscribe_revocations();
        for _ in 0..2 {
            relay
                .send_frame(Request::Unpair {
                    pairing_id: "pair_1".into(),
                })
                .await
                .unwrap();
        }
        for _ in 0..2 {
            dispatch_relay_response(
                &relay.inner,
                Response::Unpaired {
                    pairing_id: "pair_1".into(),
                },
            );
        }
        assert!(revocations.try_recv().is_err());
        dispatch_relay_response(
            &relay.inner,
            Response::Unpaired {
                pairing_id: "pair_1".into(),
            },
        );
        assert_eq!(revocations.try_recv().unwrap(), "pair_1");
    }
}
