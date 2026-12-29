use super::*;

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

pub(super) struct PreparedPhonePair {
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

pub(super) async fn prepare_direct_pair_candidates(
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

pub(super) async fn finish_direct_phone_pair<V>(
    prepared: PreparedPhonePair,
    verify: &mut Option<V>,
) -> Result<(Phone, Credentials), Failure>
where
    V: FnOnce(String, oneshot::Sender<()>),
{
    let (tx, rx) = oneshot::channel();
    verify.take().ok_or(Failure::Cancelled)?(prepared.sas, tx);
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

pub(super) fn direct_candidates(credentials: &Credentials) -> Vec<String> {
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

pub(super) async fn prepare_direct_resume_candidates(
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
