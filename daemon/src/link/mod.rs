//! Outbound relay session host: pairing, saved credentials and reconnect loop.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use native_agent_protocol::app::{Interaction, Status as LinkStatus, Update, View};
use relay_probe::{
    Failure,
    sessions::{self, Credentials, Host},
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use crate::local::{HostStatus, ServerMessage};
use crate::state::{self, SavedLink};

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

pub struct Reply {
    pub id: u64,
    pub view: View,
}

pub struct Channels {
    pub out: mpsc::UnboundedSender<ServerMessage>,
    pub control: mpsc::UnboundedReceiver<Control>,
    pub replies: mpsc::UnboundedReceiver<Reply>,
    pub snapshots: watch::Receiver<Option<View>>,
}

enum Flow {
    Idle,
    Detached,
}

enum Attempt {
    Resumed(Result<Host, Failure>),
    Control(Option<Control>),
}

enum LinkEnd {
    Failed(Failure),
}

enum WaitEnd {
    Retry,
    Forget,
    Detached,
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
        View::Sessions { sessions, .. } => sessions
            .iter()
            .find(|session| session.status == LinkStatus::Approval)
            .map(|session| format!("session:{}", session.id)),
        _ => None,
    }
}

fn send_status(out: &mpsc::UnboundedSender<ServerMessage>, status: HostStatus) {
    let _ = out.send(ServerMessage::Status { status });
}

fn switch_saved_workspace(
    dir: &Path,
    saved: &mut Option<SavedLink>,
    workspace: String,
    workspace_name: String,
) -> bool {
    let Some(info) = saved.as_mut() else {
        return false;
    };
    info.workspace = workspace;
    info.workspace_name = workspace_name;
    state::save_saved_link(dir, Some(info)).is_ok()
}

async fn forget(
    dir: &Path,
    saved: &mut Option<SavedLink>,
    credentials: &Credentials,
    out: &mpsc::UnboundedSender<ServerMessage>,
) {
    let _ = state::save_saved_link(dir, None);
    *saved = None;
    let _ = timeout(
        Duration::from_secs(2),
        sessions::revoke_host_credentials(credentials),
    )
    .await;
    send_status(out, HostStatus::Off);
}

pub async fn run_host(
    dir: std::path::PathBuf,
    mut saved: Option<SavedLink>,
    mut channels: Channels,
) {
    loop {
        let Some(control) = channels.control.recv().await else {
            return;
        };
        match control {
            Control::Begin {
                address,
                workspace,
                workspace_name,
            } => {
                if begin(
                    &dir,
                    &mut saved,
                    &address,
                    &workspace,
                    &workspace_name,
                    &mut channels,
                )
                .await
                .is_detached()
                {
                    return;
                }
            }
            Control::Attach {
                workspace,
                workspace_name: _,
            } => {
                let Some(info) = saved.clone().filter(|saved| saved.workspace == workspace) else {
                    send_status(&channels.out, HostStatus::Off);
                    continue;
                };
                if connect_and_serve(&dir, &mut saved, None, &info, &mut channels)
                    .await
                    .is_detached()
                {
                    return;
                }
            }
            Control::Switch {
                workspace,
                workspace_name,
            } => {
                let _ = switch_saved_workspace(&dir, &mut saved, workspace, workspace_name);
                let Some(info) = saved.clone() else {
                    continue;
                };
                if connect_and_serve(&dir, &mut saved, None, &info, &mut channels)
                    .await
                    .is_detached()
                {
                    return;
                }
            }
            Control::Confirm => {}
            Control::Forget => {
                if let Some(info) = saved.take() {
                    let _ = state::save_saved_link(&dir, None);
                    let _ = timeout(
                        Duration::from_secs(2),
                        sessions::revoke_host_credentials(&info.credentials),
                    )
                    .await;
                }
                send_status(&channels.out, HostStatus::Off);
            }
        }
    }
}

impl Flow {
    fn is_detached(&self) -> bool {
        matches!(self, Self::Detached)
    }
}

async fn begin(
    dir: &Path,
    saved: &mut Option<SavedLink>,
    address: &str,
    workspace: &str,
    workspace_name: &str,
    channels: &mut Channels,
) -> Flow {
    let out = channels.out.clone();
    send_status(&out, HostStatus::Connecting);
    let confirm: Arc<Mutex<Option<oneshot::Sender<()>>>> = Arc::new(Mutex::new(None));
    let confirm_callback = confirm.clone();
    let publish_out = out.clone();
    let verify_out = out.clone();
    let pair = sessions::host_pair(
        address,
        move |ticket| {
            let _ = publish_out.send(ServerMessage::Invitation { ticket });
        },
        move |code, tx| {
            *confirm_callback
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(tx);
            let _ = verify_out.send(ServerMessage::Verify { code });
        },
    );
    tokio::pin!(pair);
    let result = loop {
        tokio::select! {
            biased;
            result = &mut pair => break result,
            control = channels.control.recv() => match control {
                Some(Control::Confirm) => {
                    if let Some(tx) = confirm.lock().unwrap_or_else(|error| error.into_inner()).take() {
                        let _ = tx.send(());
                    }
                    send_status(&out, HostStatus::Confirmed);
                }
                Some(Control::Forget) => {
                    send_status(&out, HostStatus::Off);
                    return Flow::Idle;
                }
                Some(Control::Begin { .. }) | Some(Control::Attach { .. }) | Some(Control::Switch { .. }) => {}
                None => return Flow::Detached,
            },
        }
    };
    match result {
        Ok((link, credentials)) => {
            let info = SavedLink {
                workspace: workspace.to_owned(),
                workspace_name: workspace_name.to_owned(),
                credentials,
            };
            let _ = state::save_saved_link(dir, Some(&info));
            *saved = Some(info.clone());
            send_status(&out, HostStatus::Online);
            connect_and_serve(dir, saved, Some(link), &info, channels).await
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

async fn connect_and_serve(
    dir: &Path,
    saved: &mut Option<SavedLink>,
    initial: Option<Host>,
    info: &SavedLink,
    channels: &mut Channels,
) -> Flow {
    let credentials = info.credentials.clone();
    let out = channels.out.clone();
    let control = &mut channels.control;
    let replies = &mut channels.replies;
    let snapshots = &mut channels.snapshots;
    let mut initial = initial;
    let mut retry = Duration::from_millis(500);
    let mut last_pushed: Option<String> = None;
    let mut next_request_id = 0u64;
    loop {
        let mut link = match initial.take() {
            Some(link) => link,
            None => {
                send_status(&out, HostStatus::Reconnecting);
                let outcome = tokio::select! {
                    biased;
                    control = control.recv() => Attempt::Control(control),
                    result = sessions::host_resume(&credentials) => Attempt::Resumed(result),
                };
                match outcome {
                    Attempt::Control(Some(Control::Forget)) => {
                        forget(dir, saved, &credentials, &out).await;
                        return Flow::Idle;
                    }
                    Attempt::Control(Some(_)) => continue,
                    Attempt::Control(None) => return Flow::Detached,
                    Attempt::Resumed(Ok(link)) => link,
                    Attempt::Resumed(Err(err)) if is_permanent(err) => {
                        let _ = state::save_saved_link(dir, None);
                        *saved = None;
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
                            saved,
                            control,
                            &out,
                            snapshots,
                            &credentials,
                            &mut retry,
                            &mut last_pushed,
                        )
                        .await
                        {
                            WaitEnd::Retry => continue,
                            WaitEnd::Forget => return Flow::Idle,
                            WaitEnd::Detached => return Flow::Detached,
                        }
                    }
                }
            }
        };
        send_status(&out, HostStatus::Online);
        retry = Duration::from_millis(500);
        let mut last_phone_id = 0u64;
        let mut last_view: Option<View> = None;
        let mut pending: Option<(u64, u64)> = None;
        let end = loop {
            tokio::select! {
                biased;
                control = control.recv() => match control {
                    Some(Control::Forget) => {
                        let _ = timeout(Duration::from_secs(1), link.revoke()).await;
                        let _ = state::save_saved_link(dir, None);
                        *saved = None;
                        send_status(&out, HostStatus::Off);
                        return Flow::Idle;
                    }
                    Some(Control::Switch { workspace, workspace_name }) => {
                        let _ = switch_saved_workspace(dir, saved, workspace, workspace_name);
                    }
                    Some(_) => continue,
                    None => return Flow::Detached,
                },
                reply = replies.recv(), if pending.is_some() => {
                    let Some(reply) = reply else { return Flow::Detached; };
                    let Some((phone_id, request_id)) = pending else { continue; };
                    if reply.id != request_id {
                        continue;
                    }
                    pending = None;
                    let update = Update { reply: phone_id, view: reply.view.clone() };
                    if let Err(err) = link.send(&update).await {
                        break LinkEnd::Failed(err);
                    }
                    if matches!(reply.view, View::Sessions { .. } | View::Conversation { .. }) {
                        last_view = Some(reply.view);
                    }
                },
                result = link.recv(), if pending.is_none() => {
                    let frame = match result {
                        Ok(frame) => frame,
                        Err(err) => break LinkEnd::Failed(err),
                    };
                    let query = match frame {
                        native_agent_protocol::app::HostFrame::Phone(native_agent_protocol::app::PhoneFrame::AttachmentStart { meta, total }) => {
                            if out.send(ServerMessage::AttachmentStart { meta, total }).is_err() {
                                return Flow::Detached;
                            }
                            continue;
                        }
                        native_agent_protocol::app::HostFrame::Phone(native_agent_protocol::app::PhoneFrame::AttachmentChunk { id, index, total, data }) => {
                            if out.send(ServerMessage::AttachmentChunk { id, index, total, data }).is_err() {
                                return Flow::Detached;
                            }
                            continue;
                        }
                        native_agent_protocol::app::HostFrame::Query(query) => query,
                    };
                    if query.id <= last_phone_id {
                        break LinkEnd::Failed(Failure::Protocol);
                    }
                    last_phone_id = query.id;
                    next_request_id += 1;
                    pending = Some((query.id, next_request_id));
                    if out.send(ServerMessage::Request { id: next_request_id, command: query.command }).is_err() {
                        return Flow::Detached;
                    }
                },
                changed = snapshots.changed(), if pending.is_none() => {
                    if changed.is_err() {
                        return Flow::Detached;
                    }
                    let view = snapshots.borrow_and_update().clone();
                    if let Some(view) = view
                        && last_view.as_ref() != Some(&view)
                    {
                        if let Err(err) = link.send(&Update { reply: 0, view: view.clone() }).await {
                            break LinkEnd::Failed(err);
                        }
                        last_view = Some(view);
                    }
                },
            }
        };
        match end {
            LinkEnd::Failed(err) if is_permanent(err) => {
                let _ = state::save_saved_link(dir, None);
                *saved = None;
                let _ = timeout(Duration::from_secs(1), link.revoke()).await;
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
                    saved,
                    control,
                    &out,
                    snapshots,
                    &credentials,
                    &mut retry,
                    &mut last_pushed,
                )
                .await
                {
                    WaitEnd::Retry => {}
                    WaitEnd::Forget => return Flow::Idle,
                    WaitEnd::Detached => return Flow::Detached,
                }
            }
        }
    }
}

async fn wait_disconnected(
    dir: &Path,
    saved: &mut Option<SavedLink>,
    control: &mut mpsc::UnboundedReceiver<Control>,
    out: &mpsc::UnboundedSender<ServerMessage>,
    snapshots: &watch::Receiver<Option<View>>,
    credentials: &Credentials,
    retry: &mut Duration,
    last_pushed: &mut Option<String>,
) -> WaitEnd {
    let deadline = tokio::time::Instant::now() + *retry;
    loop {
        let snapshot = snapshots.borrow().clone();
        if let Some(view) = snapshot
            && let Some(key) = approval_key(&view)
            && last_pushed.as_ref() != Some(&key)
        {
            let _ = timeout(Duration::from_secs(2), sessions::host_push(credentials)).await;
            *last_pushed = Some(key);
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            *retry = (*retry * 2).min(Duration::from_secs(4));
            return WaitEnd::Retry;
        }
        let step = (deadline - now).min(Duration::from_millis(250));
        tokio::select! {
            biased;
            control = control.recv() => match control {
                Some(Control::Forget) => {
                    forget(dir, saved, credentials, out).await;
                    return WaitEnd::Forget;
                }
                Some(Control::Switch { workspace, workspace_name }) => {
                    if switch_saved_workspace(dir, saved, workspace, workspace_name) {
                        *retry = Duration::from_millis(500);
                        return WaitEnd::Retry;
                    }
                }
                Some(_) => {}
                None => return WaitEnd::Detached,
            },
            _ = tokio::time::sleep(step) => {}
        }
    }
}
