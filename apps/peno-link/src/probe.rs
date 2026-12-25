//! Disposable Link v2 relay self-test. Ephemeral identities are revoked afterwards.

use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use peno_protocol::link::{Request, Response, Role, Transport};
use tokio::sync::oneshot;

use crate::identity::Identity;
use crate::session::{
    self, finish_transport, handshake, noise_state, prologue, random_bytes, random_code, random_id,
    register, revoke_registered, splice, wait_pending,
};
use crate::transport::relay;
use crate::{Failure, endpoint, pairing::offer_deadline};

type Cleanup = Vec<(Identity, Role, String)>;

/// Run a local host/phone round trip through `relay`. `passed` receives four phase durations.
pub async fn run(
    relay_url: &str,
    mut passed: impl FnMut(Duration),
    cancel: oneshot::Receiver<()>,
) -> Result<(), Failure> {
    let relay_url = endpoint::normalize_relay(relay_url).map_err(|_| Failure::Address)?;
    let mut cancel = cancel;
    tokio::select! {
        _ = &mut cancel => Err(Failure::Cancelled),
        result = tokio::time::timeout(Duration::from_secs(15), exercise(&relay_url, &mut passed)) => {
            result.unwrap_or(Err(Failure::Timeout))
        }
    }
}

async fn exercise(relay_url: &str, passed: &mut impl FnMut(Duration)) -> Result<(), Failure> {
    let mut cleanup = Cleanup::new();
    let result = sequence(relay_url, passed, &mut cleanup).await;
    for (identity, role, token) in cleanup {
        revoke_registered(relay_url, &identity, role, &token).await;
    }
    result
}

async fn sequence(
    relay_url: &str,
    passed: &mut impl FnMut(Duration),
    cleanup: &mut Cleanup,
) -> Result<(), Failure> {
    let start = Instant::now();
    let host = Identity::generate().map_err(|_| Failure::Protocol)?;
    let phone = Identity::generate().map_err(|_| Failure::Protocol)?;
    let (host_socket, phone_socket) =
        tokio::try_join!(relay::connect(relay_url), relay::connect(relay_url),)?;
    let mut host_socket = host_socket;
    let mut phone_socket = phone_socket;
    passed(start.elapsed());

    let started = Instant::now();
    let (host_token, host_push) =
        register(&mut host_socket, &host, Role::Host, "Peno test host").await?;
    cleanup.push((host.clone(), Role::Host, host_token));
    let (phone_token, phone_push) =
        register(&mut phone_socket, &phone, Role::Mobile, "Peno test phone").await?;
    cleanup.push((phone.clone(), Role::Mobile, phone_token));
    passed(started.elapsed());

    let started = Instant::now();
    let pairing_id = random_id()?;
    let code = random_code()?;
    let secret = URL_SAFE_NO_PAD.encode(random_bytes::<32>()?);
    let expires_at = offer_deadline(session::now_secs()?);
    relay::send_request(
        &mut host_socket,
        Request::OfferRegister {
            pairing_id: pairing_id.clone(),
            code: code.clone(),
            expires_at,
        },
    )
    .await?;
    match relay::read(&mut host_socket).await? {
        Response::OfferRegistered {
            pairing_id: got,
            expires_at: got_expires,
        } if got == pairing_id && got_expires == expires_at => {}
        _ => return Err(Failure::Protocol),
    }
    relay::send_request(&mut phone_socket, Request::PairClaim { code }).await?;
    let (host_pending, phone_pending) = tokio::try_join!(
        wait_pending(&mut host_socket, &pairing_id),
        wait_pending(&mut phone_socket, &pairing_id),
    )?;
    if host_pending.peer_id != phone.device_id
        || host_pending.public_key != phone.public_key
        || phone_pending.peer_id != host.device_id
        || phone_pending.public_key != host.public_key
    {
        return Err(Failure::Mismatch);
    }
    let context = prologue(
        Transport::Relay,
        &host.device_id,
        &phone.device_id,
        &pairing_id,
    );
    let mut host_noise = noise_state(
        &host.private_key,
        &phone.public_key,
        &secret,
        &context,
        false,
    )?;
    let mut phone_noise = noise_state(
        &phone.private_key,
        &host.public_key,
        &secret,
        &context,
        true,
    )?;
    tokio::try_join!(
        handshake(&mut host_socket, &pairing_id, &mut host_noise),
        handshake(&mut phone_socket, &pairing_id, &mut phone_noise),
    )?;
    let (host_approve, host_rx) = oneshot::channel();
    let _ = host_approve.send(());
    let (phone_approve, phone_rx) = oneshot::channel();
    let _ = phone_approve.send(());
    tokio::try_join!(
        session::confirm_pair(&mut host_socket, &pairing_id, host_rx),
        session::confirm_pair(&mut phone_socket, &pairing_id, phone_rx),
    )?;
    tokio::try_join!(
        splice(&mut host_socket, &pairing_id),
        splice(&mut phone_socket, &pairing_id),
    )?;
    let (mut host_link, mut phone_link) = tokio::try_join!(
        finish_transport::<(), ()>(host_socket, pairing_id.clone(), host_noise, host_push),
        finish_transport::<(), ()>(phone_socket, pairing_id, phone_noise, phone_push),
    )?;
    passed(started.elapsed());

    let started = Instant::now();
    let challenge = random_bytes::<32>()?;
    host_link.send_bytes(&challenge).await?;
    let echo = phone_link.receive_bytes().await?;
    if echo != challenge {
        return Err(Failure::Mismatch);
    }
    phone_link.send_bytes(&echo).await?;
    if host_link.receive_bytes().await? != challenge {
        return Err(Failure::Mismatch);
    }
    passed(started.elapsed());
    Ok(())
}
