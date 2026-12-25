//! Outbound relay and direct LAN session host: pairing, saved credentials and reconnect loop.

pub mod direct;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use peno_link::invite::Invite;
use peno_link::link::{MAX_DIRECT_ENDPOINTS, Role, Transport};
use peno_link::session::{self, Credentials, Host};
use peno_link::{Failure, Offer, invite, normalize_relay};
use peno_protocol::app::{Interaction, Status as LinkStatus, Update, View};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::{Instant, timeout};

use crate::api::engine::EngineHandle;
use crate::local::{HostStatus, ServerMessage};
use crate::state::{self, HostIdentityState, LinkRecord};

use self::direct::{DirectEvent, DirectHub};

const MOBILE_LINK_ID: u64 = 1;
const DIRECT_URL_WAIT: Duration = Duration::from_secs(1);
const RELAY_CANCEL_WAIT: Duration = Duration::from_secs(2);

pub enum Control {
    Begin {
        address: String,
        workspace: String,
        workspace_name: String,
    },
    Attach {
        workspace: String,
        workspace_name: String,
    },
    Switch {
        workspace: String,
        workspace_name: String,
    },
    Confirm,
    Forget,
}

pub struct Channels {
    pub out: broadcast::Sender<ServerMessage>,
    pub control: mpsc::UnboundedReceiver<Control>,
    pub engine: EngineHandle,
    pub direct: DirectHub,
    pub direct_events: mpsc::UnboundedReceiver<DirectEvent>,
}

enum Flow {
    Idle,
    Detached,
    Failed(Failure),
}

#[allow(clippy::large_enum_variant)]
enum Attempt {
    Resumed(Result<Box<Host>, Failure>),
    Direct(Option<DirectEvent>),
    Control(Option<Control>),
}

enum LinkEnd {
    Failed(Failure),
    Replaced(Box<Host>),
}

enum WaitEnd {
    Retry,
    Forget,
    Detached,
    Direct(Box<Host>),
}

#[allow(clippy::large_enum_variant)]
enum IdleEvent {
    Control(Option<Control>),
    Direct(Option<DirectEvent>),
}

enum ConfirmTarget {
    Relay(oneshot::Sender<()>),
    Direct(oneshot::Sender<bool>),
}

type ConfirmSlot = Arc<Mutex<Option<ConfirmTarget>>>;

struct RetryState {
    delay: Duration,
    last_pushed: Option<String>,
}

fn is_permanent(failure: Failure) -> bool {
    matches!(
        failure,
        Failure::Address
            | Failure::Invitation
            | Failure::Mismatch
            | Failure::Protocol
            | Failure::Cancelled
    )
}

fn approval_key(view: &View) -> Option<String> {
    match view {
        View::Conversation {
            interaction: Some(Interaction::Approval { request_id, .. }),
            ..
        } => Some(request_id.clone()),
        View::Workspaces {
            active, workspaces, ..
        } => workspaces
            .iter()
            .find(|w| w.id == *active)?
            .sessions
            .iter()
            .find(|session| session.status == LinkStatus::Approval)
            .map(|session| format!("session:{}", session.id)),
        View::Sessions { sessions, .. } => sessions
            .iter()
            .find(|session| session.status == LinkStatus::Approval)
            .map(|session| format!("session:{}", session.id)),
        _ => None,
    }
}

fn send_status(out: &broadcast::Sender<ServerMessage>, status: HostStatus) {
    let _ = out.send(ServerMessage::Status { status });
}

fn send_message(out: &broadcast::Sender<ServerMessage>, message: ServerMessage) {
    let _ = out.send(message);
}

fn switch_saved_workspace(
    dir: &Path,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    workspace: String,
    workspace_name: String,
) -> bool {
    let Some(info) = active.as_mut() else {
        return false;
    };
    info.workspace = workspace;
    info.workspace_name = workspace_name;
    let record = info.clone();
    if let Some(existing) = links.iter_mut().find(|link| link.link_id == record.link_id) {
        *existing = record;
    } else {
        links.push(record);
    }
    state::save_links(dir, links).is_ok()
}

fn remove_link(
    dir: &Path,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    direct: &DirectHub,
) {
    if let Some(info) = active.take() {
        direct.remove_pairing(&info.credentials.pairing_id);
        links.retain(|link| link.link_id != info.link_id);
        let _ = state::save_links(dir, links);
    }
}

async fn forget(
    dir: &Path,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    credentials: &Credentials,
    out: &broadcast::Sender<ServerMessage>,
    engine: &EngineHandle,
    direct: &DirectHub,
) {
    direct.remove_pairing(&credentials.pairing_id);
    remove_link(dir, active, links, direct);
    engine.clear_mobile(MOBILE_LINK_ID);
    let _ = timeout(
        Duration::from_secs(2),
        session::unpair(credentials, Role::Host),
    )
    .await;
    send_status(out, HostStatus::Off);
}

fn remaining_until(expires_at: i64) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    Duration::from_secs((expires_at - now).max(0) as u64)
}

fn build_invitation(
    identity: &peno_link::Identity,
    offer: &Offer,
    relay: Option<&str>,
    direct: &[String],
) -> Result<String, Failure> {
    let invite = Invite {
        host: identity.device_id.clone(),
        key: identity.public_key.clone(),
        pairing: offer.pairing_id.clone(),
        code: offer.code.clone(),
        secret: offer.secret.clone(),
        relay: relay.map(str::to_owned),
        direct: direct.to_vec(),
    };
    invite::encode(&invite).map_err(|_| Failure::Invitation)
}

async fn stop_relay(
    cancel: &mut Option<oneshot::Sender<()>>,
    handle: &mut Option<tokio::task::JoinHandle<()>>,
) {
    if let Some(tx) = cancel.take() {
        let _ = tx.send(());
    }
    if let Some(handle) = handle.take() {
        let _ = timeout(RELAY_CANCEL_WAIT, handle).await;
    }
}

fn clear_confirm(confirm: &ConfirmSlot, direct_only: bool) {
    let mut slot = confirm.lock().unwrap_or_else(|error| error.into_inner());
    if direct_only {
        if matches!(&*slot, Some(ConfirmTarget::Direct(_))) {
            *slot = None;
        }
    } else if matches!(&*slot, Some(ConfirmTarget::Relay(_))) {
        *slot = None;
    }
}

pub async fn run_host(dir: std::path::PathBuf, initial: Vec<LinkRecord>, mut channels: Channels) {
    if let Some(failure) = drive_host(&dir, initial, &mut channels).await {
        send_status(
            &channels.out,
            HostStatus::Failed {
                failure: failure.into(),
            },
        );
    }
}

async fn next_idle(channels: &mut Channels) -> IdleEvent {
    tokio::select! {
        biased;
        control = channels.control.recv() => IdleEvent::Control(control),
        event = channels.direct_events.recv() => IdleEvent::Direct(event),
    }
}

async fn drive_host(
    dir: &Path,
    initial: Vec<LinkRecord>,
    channels: &mut Channels,
) -> Option<Failure> {
    let Ok(mut host) = state::load_identity(dir) else {
        return Some(Failure::Transport);
    };
    let mut links = initial;
    let mut active = links.first().cloned();
    if let Some(info) = active.clone() {
        match connect_and_serve(dir, &mut active, &mut links, None, &info, channels).await {
            Flow::Failed(error) => return Some(error),
            Flow::Detached => return None,
            Flow::Idle => {}
        }
    }
    loop {
        match next_idle(channels).await {
            IdleEvent::Control(Some(Control::Begin {
                address,
                workspace,
                workspace_name,
            })) => match begin(
                dir,
                &mut host,
                &mut active,
                &mut links,
                &address,
                &workspace,
                &workspace_name,
                channels,
            )
            .await
            {
                Flow::Failed(error) => return Some(error),
                Flow::Detached => return None,
                Flow::Idle => {}
            },
            IdleEvent::Control(Some(Control::Attach {
                workspace,
                workspace_name: _,
            })) => {
                let Some(info) = links
                    .iter()
                    .find(|link| link.workspace == workspace)
                    .cloned()
                else {
                    send_status(&channels.out, HostStatus::Off);
                    continue;
                };
                active = Some(info.clone());
                if let Flow::Failed(error) =
                    connect_and_serve(dir, &mut active, &mut links, None, &info, channels).await
                {
                    return Some(error);
                }
            }
            IdleEvent::Control(Some(Control::Switch {
                workspace,
                workspace_name,
            })) => {
                let _ =
                    switch_saved_workspace(dir, &mut active, &mut links, workspace, workspace_name);
                let Some(info) = active.clone() else {
                    continue;
                };
                if let Flow::Failed(error) =
                    connect_and_serve(dir, &mut active, &mut links, None, &info, channels).await
                {
                    return Some(error);
                }
            }
            IdleEvent::Control(Some(Control::Confirm)) => {}
            IdleEvent::Control(Some(Control::Forget)) => {
                if let Some(info) = active.clone() {
                    forget(
                        dir,
                        &mut active,
                        &mut links,
                        &info.credentials,
                        &channels.out,
                        &channels.engine,
                        &channels.direct,
                    )
                    .await;
                } else {
                    remove_link(dir, &mut active, &mut links, &channels.direct);
                    send_status(&channels.out, HostStatus::Off);
                }
            }
            IdleEvent::Control(None) => return None,
            IdleEvent::Direct(Some(DirectEvent::Resumed { pairing_id, link })) => {
                let Some(info) = links
                    .iter()
                    .find(|link| link.credentials.pairing_id == pairing_id)
                    .cloned()
                else {
                    continue;
                };
                active = Some(info.clone());
                if let Flow::Failed(error) =
                    connect_and_serve(dir, &mut active, &mut links, Some(*link), &info, channels)
                        .await
                {
                    return Some(error);
                }
            }
            IdleEvent::Direct(Some(DirectEvent::Verify { reply, .. })) => {
                let _ = reply.send(false);
            }
            IdleEvent::Direct(Some(DirectEvent::Paired { .. }))
            | IdleEvent::Direct(Some(DirectEvent::PairFailed { .. }))
            | IdleEvent::Direct(Some(DirectEvent::Disabled)) => {}
            IdleEvent::Direct(None) => return None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn begin(
    dir: &Path,
    host: &mut HostIdentityState,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    address: &str,
    workspace: &str,
    workspace_name: &str,
    channels: &mut Channels,
) -> Flow {
    let out = channels.out.clone();
    send_status(&out, HostStatus::Connecting);
    let mut identity = host.identity.clone();
    let lan_desired = channels
        .engine
        .latest()
        .await
        .is_some_and(|snapshot| snapshot.lan_access);
    let direct_urls: Vec<String> = channels
        .direct
        .await_urls(lan_desired, DIRECT_URL_WAIT)
        .await
        .into_iter()
        .take(MAX_DIRECT_ENDPOINTS)
        .collect();
    let relay = if address.trim().is_empty() {
        None
    } else {
        match normalize_relay(address) {
            Ok(url) => Some(url),
            Err(_) => {
                send_status(
                    &out,
                    HostStatus::Failed {
                        failure: Failure::Address.into(),
                    },
                );
                return Flow::Idle;
            }
        }
    };
    if relay.is_none() && direct_urls.is_empty() {
        send_status(
            &out,
            HostStatus::Failed {
                failure: Failure::Address.into(),
            },
        );
        return Flow::Idle;
    }
    let offer = match Offer::new() {
        Ok(offer) => offer,
        Err(error) => {
            send_status(
                &out,
                HostStatus::Failed {
                    failure: error.into(),
                },
            );
            return Flow::Idle;
        }
    };
    let relay_token = if let Some(relay_url) = relay.as_deref() {
        let existing = host.relay_tokens.get(relay_url).cloned();
        match timeout(
            Duration::from_secs(10),
            session::ensure_relay_token(relay_url, &mut identity, existing.as_deref()),
        )
        .await
        {
            Ok(Ok(token)) => {
                host.identity = identity.clone();
                host.relay_tokens
                    .insert(relay_url.to_owned(), token.clone());
                channels.direct.set_identity(identity.clone());
                let _ = state::save_identity(dir, host);
                Some(token)
            }
            Ok(Err(error)) => {
                send_status(
                    &out,
                    HostStatus::Failed {
                        failure: error.into(),
                    },
                );
                return Flow::Idle;
            }
            Err(_) => {
                send_status(
                    &out,
                    HostStatus::Failed {
                        failure: Failure::Timeout.into(),
                    },
                );
                return Flow::Idle;
            }
        }
    } else {
        None
    };

    channels
        .direct
        .add_pending(offer.clone(), direct_urls.clone());
    let mut direct_pending = true;
    let confirm: ConfirmSlot = Arc::new(Mutex::new(None));
    let published = Arc::new(AtomicBool::new(false));
    let (relay_tx, mut relay_rx) =
        mpsc::unbounded_channel::<Result<(Host, Credentials), Failure>>();
    let mut relay_active = false;
    let mut cancel_tx: Option<oneshot::Sender<()>> = None;
    let mut relay_handle: Option<tokio::task::JoinHandle<()>> = None;
    if let (Some(relay_url), Some(token)) = (relay.clone(), relay_token) {
        let (cancel_send, cancel_rx) = oneshot::channel();
        cancel_tx = Some(cancel_send);
        let identity_clone = identity.clone();
        let offer_clone = offer.clone();
        let direct_clone = direct_urls.clone();
        let publish_out = out.clone();
        let published_flag = published.clone();
        let verify_out = out.clone();
        let confirm_slot = confirm.clone();
        relay_handle = Some(tokio::spawn(async move {
            let outcome = session::host_pair_relay(
                &relay_url,
                &identity_clone,
                &token,
                &offer_clone,
                &direct_clone,
                move |ticket| {
                    published_flag.store(true, Ordering::SeqCst);
                    send_message(&publish_out, ServerMessage::Invitation { ticket });
                },
                move |code, tx| {
                    *confirm_slot
                        .lock()
                        .unwrap_or_else(|error| error.into_inner()) =
                        Some(ConfirmTarget::Relay(tx));
                    send_message(&verify_out, ServerMessage::Verify { code });
                },
                cancel_rx,
            )
            .await;
            let _ = relay_tx.send(outcome);
        }));
        relay_active = true;
    } else {
        match build_invitation(&identity, &offer, None, &direct_urls) {
            Ok(ticket) => {
                published.store(true, Ordering::SeqCst);
                send_message(&out, ServerMessage::Invitation { ticket });
            }
            Err(error) => {
                channels.direct.remove_pending(&offer.pairing_id);
                send_status(
                    &out,
                    HostStatus::Failed {
                        failure: error.into(),
                    },
                );
                return Flow::Idle;
            }
        }
    }

    let expiry = tokio::time::sleep_until(Instant::now() + remaining_until(offer.expires_at));
    tokio::pin!(expiry);
    let result: Result<(Host, Credentials), Failure> = loop {
        tokio::select! {
            biased;
            _ = &mut expiry => {
                channels.direct.remove_pending(&offer.pairing_id);
                stop_relay(&mut cancel_tx, &mut relay_handle).await;
                clear_confirm(&confirm, true);
                clear_confirm(&confirm, false);
                send_status(&out, HostStatus::Failed { failure: Failure::Timeout.into() });
                return Flow::Idle;
            }
            outcome = relay_rx.recv(), if relay_active => {
                relay_active = false;
                if let Some(handle) = relay_handle.take() {
                    let _ = timeout(RELAY_CANCEL_WAIT, handle).await;
                }
                match outcome.unwrap_or(Err(Failure::Transport)) {
                    Ok((link, credentials)) => {
                        channels.direct.remove_pending(&offer.pairing_id);
                        clear_confirm(&confirm, true);
                        break Ok((link, credentials));
                    }
                    Err(error) => {
                        clear_confirm(&confirm, false);
                        if !published.load(Ordering::SeqCst) || !direct_pending {
                            channels.direct.remove_pending(&offer.pairing_id);
                            send_status(&out, HostStatus::Failed { failure: error.into() });
                            return Flow::Idle;
                        }
                        continue;
                    }
                }
            }
            event = channels.direct_events.recv() => match event {
                Some(DirectEvent::Verify { pairing_id, code, reply }) => {
                    if pairing_id == offer.pairing_id && direct_pending {
                        *confirm.lock().unwrap_or_else(|error| error.into_inner()) =
                            Some(ConfirmTarget::Direct(reply));
                        send_message(&out, ServerMessage::Verify { code });
                    } else {
                        let _ = reply.send(false);
                    }
                }
                Some(DirectEvent::Paired { pairing_id, link, credentials }) => {
                    if pairing_id == offer.pairing_id && direct_pending {
                        channels.direct.remove_pending(&offer.pairing_id);
                        stop_relay(&mut cancel_tx, &mut relay_handle).await;
                        clear_confirm(&confirm, false);
                        break Ok((*link, credentials));
                    }
                    drop(link);
                }
                Some(DirectEvent::PairFailed { pairing_id, failure }) => {
                    if pairing_id == offer.pairing_id {
                        channels.direct.remove_pending(&offer.pairing_id);
                        direct_pending = false;
                        clear_confirm(&confirm, true);
                        if relay_handle.is_none() {
                            send_status(&out, HostStatus::Failed { failure: failure.into() });
                            return Flow::Idle;
                        }
                    }
                }
                Some(DirectEvent::Disabled) => {
                    channels.direct.remove_pending(&offer.pairing_id);
                    direct_pending = false;
                    clear_confirm(&confirm, true);
                    if relay_handle.is_none() {
                        send_status(&out, HostStatus::Failed { failure: Failure::Address.into() });
                        return Flow::Idle;
                    }
                }
                Some(DirectEvent::Resumed { link, .. }) => drop(link),
                None => return Flow::Detached,
            },
            control = channels.control.recv() => match control {
                Some(Control::Confirm) => {
                    let target = confirm.lock().unwrap_or_else(|error| error.into_inner()).take();
                    match target {
                        Some(ConfirmTarget::Relay(tx)) => {
                            let _ = tx.send(());
                        }
                        Some(ConfirmTarget::Direct(reply)) => {
                            let _ = reply.send(true);
                        }
                        None => {}
                    }
                    send_status(&out, HostStatus::Confirmed);
                }
                Some(Control::Forget) => {
                    channels.direct.remove_pending(&offer.pairing_id);
                    stop_relay(&mut cancel_tx, &mut relay_handle).await;
                    clear_confirm(&confirm, true);
                    clear_confirm(&confirm, false);
                    if let Some(info) = active.clone() {
                        forget(
                            dir,
                            active,
                            links,
                            &info.credentials,
                            &out,
                            &channels.engine,
                            &channels.direct,
                        )
                        .await;
                    } else {
                        send_status(&out, HostStatus::Off);
                    }
                    return Flow::Idle;
                }
                Some(Control::Begin { .. }) | Some(Control::Attach { .. }) | Some(Control::Switch { .. }) => {}
                None => {
                    channels.direct.remove_pending(&offer.pairing_id);
                    stop_relay(&mut cancel_tx, &mut relay_handle).await;
                    return Flow::Detached;
                }
            },
        }
    };
    match result {
        Ok((link, credentials)) => {
            channels.direct.add_pairing(
                &credentials.pairing_id,
                &credentials.peer_id,
                &credentials.peer_key,
                &credentials.secret,
            );
            if !credentials.token.is_empty() {
                host.relay_tokens
                    .insert(credentials.url.clone(), credentials.token.clone());
                let _ = state::save_identity(dir, host);
            }
            let link_id = links.iter().map(|link| link.link_id).max().unwrap_or(0) + 1;
            let info = LinkRecord {
                link_id,
                workspace: workspace.to_owned(),
                workspace_name: workspace_name.to_owned(),
                credentials,
            };
            links.push(info.clone());
            let _ = state::save_links(dir, links);
            *active = Some(info.clone());
            send_status(&out, HostStatus::Online);
            connect_and_serve(dir, active, links, Some(link), &info, channels).await
        }
        Err(err) => {
            send_status(
                &out,
                HostStatus::Failed {
                    failure: err.into(),
                },
            );
            Flow::Idle
        }
    }
}

// Write consecutive parts without interleaving another reply or a live snapshot.
async fn bind_directory(engine: &EngineHandle, workspace: String) -> Result<View, Failure> {
    engine
        .mobile_subscribe(MOBILE_LINK_ID, workspace)
        .await
        .map_err(|_| Failure::Transport)?
        .ok_or(Failure::Protocol)
}

async fn send_update(link: &mut Host, update: &Update) -> Result<(), Failure> {
    if !matches!(update.view, View::Workspaces { .. }) {
        return link.send(update).await;
    }
    match update.clone().into_frames() {
        Ok(frames) => {
            for frame in frames {
                link.send(&frame).await?;
            }
            Ok(())
        }
        Err(reason) => {
            link.send(&Update {
                reply: update.reply,
                view: View::Error { reason },
            })
            .await
        }
    }
}

async fn connect_and_serve(
    dir: &Path,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    initial: Option<Host>,
    info: &LinkRecord,
    channels: &mut Channels,
) -> Flow {
    let credentials = info.credentials.clone();
    let out = channels.out.clone();
    let control = &mut channels.control;
    let engine = &channels.engine;
    let direct = &channels.direct;
    let direct_events = &mut channels.direct_events;
    let has_relay = !credentials.url.is_empty() && !credentials.token.is_empty();
    let mut initial = initial;
    let mut initial_workspace = info.workspace.clone();
    let mut retry = RetryState {
        delay: Duration::from_millis(500),
        last_pushed: None,
    };
    loop {
        let mut link = match initial.take() {
            Some(link) => link,
            None => {
                send_status(&out, HostStatus::Reconnecting);
                let outcome = if has_relay {
                    let resume = session::host_resume(&credentials);
                    tokio::pin!(resume);
                    tokio::select! {
                        biased;
                        control = control.recv() => Attempt::Control(control),
                        event = direct_events.recv() => Attempt::Direct(event),
                        result = &mut resume => Attempt::Resumed(result.map(Box::new)),
                    }
                } else {
                    tokio::select! {
                        biased;
                        control = control.recv() => Attempt::Control(control),
                        event = direct_events.recv() => Attempt::Direct(event),
                    }
                };
                match outcome {
                    Attempt::Control(Some(Control::Forget)) => {
                        forget(dir, active, links, &credentials, &out, engine, direct).await;
                        return Flow::Idle;
                    }
                    Attempt::Control(Some(Control::Switch {
                        workspace,
                        workspace_name,
                    })) => {
                        let _ =
                            switch_saved_workspace(dir, active, links, workspace, workspace_name);
                        continue;
                    }
                    Attempt::Control(Some(_)) => continue,
                    Attempt::Control(None) => return Flow::Detached,
                    Attempt::Direct(Some(DirectEvent::Resumed { pairing_id, link }))
                        if pairing_id == credentials.pairing_id =>
                    {
                        *link
                    }
                    Attempt::Direct(Some(DirectEvent::Verify { reply, .. })) => {
                        let _ = reply.send(false);
                        continue;
                    }
                    Attempt::Direct(Some(DirectEvent::Resumed { link, .. })) => {
                        drop(link);
                        continue;
                    }
                    Attempt::Direct(Some(_)) => continue,
                    Attempt::Direct(None) => return Flow::Detached,
                    Attempt::Resumed(Ok(link)) => *link,
                    Attempt::Resumed(Err(err)) if is_permanent(err) => {
                        remove_link(dir, active, links, direct);
                        engine.clear_mobile(MOBILE_LINK_ID);
                        send_status(
                            &out,
                            HostStatus::Failed {
                                failure: err.into(),
                            },
                        );
                        return Flow::Idle;
                    }
                    Attempt::Resumed(Err(_)) => {
                        match wait_disconnected(
                            dir,
                            active,
                            links,
                            control,
                            &out,
                            engine,
                            &credentials,
                            &mut retry,
                            direct,
                            direct_events,
                        )
                        .await
                        {
                            WaitEnd::Retry => continue,
                            WaitEnd::Forget => return Flow::Idle,
                            WaitEnd::Detached => return Flow::Detached,
                            WaitEnd::Direct(link) => {
                                initial = Some(*link);
                                continue;
                            }
                        }
                    }
                }
            }
        };
        send_status(&out, HostStatus::Online);
        retry.delay = Duration::from_millis(500);
        // Reattach the index subscription from one coherent logical snapshot.
        let workspace = active
            .as_ref()
            .map(|info| info.workspace.clone())
            .unwrap_or_else(|| initial_workspace.clone());
        initial_workspace = workspace.clone();
        let subscription = match bind_directory(engine, workspace).await {
            Ok(view) => view,
            Err(err) => return Flow::Failed(err),
        };
        let subscription = Update {
            reply: 0,
            view: subscription,
        };
        if let Err(err) = send_update(&mut link, &subscription).await {
            return Flow::Failed(err);
        }
        let mut last_phone_id = 0u64;
        let mut last_view = Some(subscription.view);
        let mut last_usage: Option<View> = None;
        let mut ticker = tokio::time::interval(Duration::from_millis(160));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let end = loop {
            tokio::select! {
                biased;
                control = control.recv() => match control {
                    Some(Control::Forget) => {
                        let _ = timeout(Duration::from_secs(1), link.unpair()).await;
                        remove_link(dir, active, links, direct);
                        engine.clear_mobile(MOBILE_LINK_ID);
                        send_status(&out, HostStatus::Off);
                        return Flow::Idle;
                    }
                    Some(Control::Switch { workspace, workspace_name }) => {
                        let _ = switch_saved_workspace(dir, active, links, workspace.clone(), workspace_name);
                        match bind_directory(engine, workspace).await {
                            Ok(view) => {
                                let update = Update { reply: 0, view };
                                if let Err(err) = send_update(&mut link, &update).await {
                                    break LinkEnd::Failed(err);
                                }
                                last_view = Some(update.view);
                            }
                            Err(err) => break LinkEnd::Failed(err),
                        }
                    }
                    Some(_) => continue,
                    None => return Flow::Detached,
                },
                event = direct_events.recv() => match event {
                    Some(DirectEvent::Verify { reply, .. }) => {
                        let _ = reply.send(false);
                    }
                    Some(DirectEvent::Resumed {
                        pairing_id,
                        link: new_link,
                    }) if pairing_id == credentials.pairing_id => {
                        break LinkEnd::Replaced(new_link);
                    }
                    Some(DirectEvent::Resumed { link: new_link, .. }) => {
                        drop(new_link);
                    }
                    Some(DirectEvent::Disabled) => {
                        if link.transport() == Transport::Direct {
                            break LinkEnd::Failed(Failure::Transport);
                        }
                    }
                    Some(DirectEvent::Paired { .. })
                    | Some(DirectEvent::PairFailed { .. }) => {}
                    None => return Flow::Detached,
                },
                result = link.recv() => {
                    let frame = match result {
                        Ok(frame) => frame,
                        Err(err) => break LinkEnd::Failed(err),
                    };
                    match frame {
                        peno_protocol::app::HostFrame::Phone(peno_protocol::app::PhoneFrame::AttachmentStart { meta, total }) => {
                            let frame = peno_protocol::app::PhoneFrame::AttachmentStart { meta, total };
                            let _ = engine.mobile_frame(MOBILE_LINK_ID, frame).await;
                            continue;
                        }
                        peno_protocol::app::HostFrame::Phone(peno_protocol::app::PhoneFrame::AttachmentChunk { id, index, total, data }) => {
                            let frame = peno_protocol::app::PhoneFrame::AttachmentChunk { id, index, total, data };
                            let _ = engine.mobile_frame(MOBILE_LINK_ID, frame).await;
                            continue;
                        }
                        peno_protocol::app::HostFrame::Query(query) => {
                            if query.id <= last_phone_id {
                                break LinkEnd::Failed(Failure::Protocol);
                            }
                            last_phone_id = query.id;
                            let Ok(reply) = engine.mobile_command(MOBILE_LINK_ID, query.command).await else { break LinkEnd::Failed(Failure::Transport) };
                            let update = Update { reply: query.id, view: reply.view };
                            if let Err(err) = send_update(&mut link, &update).await {
                                break LinkEnd::Failed(err);
                            }
                            if let Some((path, name)) = reply.workspace
                                && active.as_ref().is_some_and(|active| active.workspace != path)
                            {
                                let _ = switch_saved_workspace(dir, active, links, path, name);
                            }
                            if matches!(update.view, View::Workspaces { .. } | View::Sessions { .. } | View::Conversation { .. }) {
                                last_view = Some(update.view);
                            }
                        }
                    }
                },
                _ = ticker.tick() => {
                    let view = engine.mobile_snapshot(MOBILE_LINK_ID).await.ok().flatten();
                    if let Some(view) = view
                        && last_view.as_ref() != Some(&view)
                    {
                        let update = Update { reply: 0, view };
                        if let Err(err) = send_update(&mut link, &update).await {
                            break LinkEnd::Failed(err);
                        }
                        last_view = Some(update.view);
                    }
                    if let Ok(usage) = engine.mobile_usage_view().await
                        && last_usage.as_ref() != Some(&usage)
                    {
                        let update = Update { reply: 0, view: usage };
                        if let Err(err) = send_update(&mut link, &update).await {
                            break LinkEnd::Failed(err);
                        }
                        last_usage = Some(update.view);
                    }
                },
            }
        };
        match end {
            LinkEnd::Replaced(new_link) => {
                initial = Some(*new_link);
            }
            LinkEnd::Failed(err) if is_permanent(err) => {
                let _ = timeout(Duration::from_secs(1), link.unpair()).await;
                remove_link(dir, active, links, direct);
                engine.clear_mobile(MOBILE_LINK_ID);
                send_status(
                    &out,
                    HostStatus::Failed {
                        failure: err.into(),
                    },
                );
                return Flow::Idle;
            }
            LinkEnd::Failed(_) => {
                drop(link);
                send_status(&out, HostStatus::Reconnecting);
                match wait_disconnected(
                    dir,
                    active,
                    links,
                    control,
                    &out,
                    engine,
                    &credentials,
                    &mut retry,
                    direct,
                    direct_events,
                )
                .await
                {
                    WaitEnd::Retry => {}
                    WaitEnd::Forget => return Flow::Idle,
                    WaitEnd::Detached => return Flow::Detached,
                    WaitEnd::Direct(new_link) => initial = Some(*new_link),
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn wait_disconnected(
    dir: &Path,
    active: &mut Option<LinkRecord>,
    links: &mut Vec<LinkRecord>,
    control: &mut mpsc::UnboundedReceiver<Control>,
    out: &broadcast::Sender<ServerMessage>,
    engine: &EngineHandle,
    credentials: &Credentials,
    retry: &mut RetryState,
    direct: &DirectHub,
    direct_events: &mut mpsc::UnboundedReceiver<DirectEvent>,
) -> WaitEnd {
    let has_relay = !credentials.url.is_empty() && !credentials.token.is_empty();
    let deadline = tokio::time::Instant::now() + retry.delay;
    loop {
        if has_relay
            && let Some(view) = engine.mobile_snapshot(MOBILE_LINK_ID).await.ok().flatten()
            && let Some(key) = approval_key(&view)
            && retry.last_pushed.as_ref() != Some(&key)
        {
            let _ = timeout(Duration::from_secs(2), session::host_push(credentials)).await;
            retry.last_pushed = Some(key);
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            retry.delay = (retry.delay * 2).min(Duration::from_secs(4));
            return WaitEnd::Retry;
        }
        let step = (deadline - now).min(Duration::from_millis(250));
        tokio::select! {
            biased;
            control = control.recv() => match control {
                Some(Control::Forget) => {
                    forget(dir, active, links, credentials, out, engine, direct).await;
                    return WaitEnd::Forget;
                }
                Some(Control::Switch { workspace, workspace_name }) => {
                    if switch_saved_workspace(dir, active, links, workspace, workspace_name) {
                        retry.delay = Duration::from_millis(500);
                        return WaitEnd::Retry;
                    }
                }
                Some(_) => {}
                None => return WaitEnd::Detached,
            },
            event = direct_events.recv() => match event {
                Some(DirectEvent::Resumed { pairing_id, link })
                    if pairing_id == credentials.pairing_id =>
                {
                    return WaitEnd::Direct(link);
                }
                Some(DirectEvent::Resumed { link, .. }) => drop(link),
                Some(DirectEvent::Verify { reply, .. }) => {
                    let _ = reply.send(false);
                }
                Some(DirectEvent::Paired { .. })
                | Some(DirectEvent::PairFailed { .. })
                | Some(DirectEvent::Disabled) => {}
                None => return WaitEnd::Detached,
            },
            _ = tokio::time::sleep(step) => {}
        }
    }
}
