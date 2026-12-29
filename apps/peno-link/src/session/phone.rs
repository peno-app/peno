use super::*;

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

