use super::*;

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
                Response::SpliceStatus { pairing_id: id, .. } if id == pairing_id => continue,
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
            relay.unpair(&offer.pairing_id).await;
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
        relay
            .send_frame(Request::Splice {
                pairing_id: credentials.pairing_id.clone(),
            })
            .await?;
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
