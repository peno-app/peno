//! Loopback TCP server for local desktop clients and the background daemon.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use peno_protocol::app::View;
use serde::Serialize;
use serde_json::Value;
use tokio::io::BufReader;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch};

use crate::api::engine::EngineHandle;
use crate::link::direct::{DirectHub, configured_port, spawn_lan_manager};
use crate::link::{Channels, Control};
use crate::local::{
    BUILD_ID, DesktopMessage, DeviceInfo, DeviceState, Endpoint, MAX_IPC_LINE_BYTES, ServerMessage,
    endpoint_path, random_token, read_bounded_line, write_endpoint,
};
use crate::state;
use crate::state::snapshot::StateSnapshot;

/// Outbound local-client frame. Snapshots stay in `Arc` form until written so
/// per-frame delivery never deep-clones the state tree; the borrowed wire
/// wrappers below serialize exactly like `ServerMessage::State`/`CallResult`.
enum ServerOut {
    Wire(Box<ServerMessage>),
    State(Arc<StateSnapshot>),
    CallResult {
        id: u64,
        result: Result<Value, String>,
        snapshot: Option<Arc<StateSnapshot>>,
    },
}

impl From<ServerMessage> for ServerOut {
    fn from(message: ServerMessage) -> Self {
        Self::Wire(Box::new(message))
    }
}

#[derive(Serialize)]
struct StateFrameRef<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    snapshot: &'a StateSnapshot,
}

#[derive(Serialize)]
struct CallResultFrameRef<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    id: u64,
    result: &'a Result<Value, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<&'a StateSnapshot>,
}

/// Keep the full snapshot out of repeated RPC replies on one connection when
/// the exact same state object was already returned there.
fn dedupe_rpc_snapshot(
    last: &mut Option<Arc<StateSnapshot>>,
    current: Arc<StateSnapshot>,
) -> Option<Arc<StateSnapshot>> {
    if last
        .as_ref()
        .is_some_and(|previous| Arc::ptr_eq(previous, &current))
    {
        return None;
    }
    *last = Some(current.clone());
    Some(current)
}

async fn write_out<W: tokio::io::AsyncWriteExt + Unpin>(
    writer: &mut W,
    message: &ServerOut,
) -> std::io::Result<()> {
    match message {
        ServerOut::Wire(message) => crate::local::send_line(writer, message.as_ref()).await,
        ServerOut::State(snapshot) => {
            crate::local::send_line(
                writer,
                &StateFrameRef {
                    kind: "state",
                    snapshot,
                },
            )
            .await
        }
        ServerOut::CallResult {
            id,
            result,
            snapshot,
        } => {
            crate::local::send_line(
                writer,
                &CallResultFrameRef {
                    kind: "call_result",
                    id: *id,
                    result,
                    snapshot: snapshot.as_deref(),
                },
            )
            .await
        }
    }
}

#[derive(Clone)]
struct Shared {
    dir: PathBuf,
    token: Arc<String>,
    engine: EngineHandle,
    link_control: mpsc::UnboundedSender<Control>,
    link_events: broadcast::Sender<ServerMessage>,
    devices: watch::Receiver<Vec<DeviceInfo>>,
    host_name: watch::Sender<String>,
    shutdown: watch::Sender<bool>,
}

pub async fn serve(dir: PathBuf) -> std::io::Result<()> {
    serve_until(dir, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}

pub async fn serve_until<S: Future<Output = ()>>(dir: PathBuf, shutdown: S) -> std::io::Result<()> {
    crate::env_overrides::clear();
    std::fs::create_dir_all(&dir)?;
    let Some(_instance_lock) = acquire_instance_lock(&dir).await? else {
        return Ok(());
    };
    #[cfg(windows)]
    crate::private_file::protect_existing_state(&dir)?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let token = random_token().map_err(std::io::Error::other)?;
    write_endpoint(
        &dir,
        &Endpoint {
            port,
            token: token.clone(),
            pid: std::process::id(),
        },
    )?;

    let engine = EngineHandle::spawn(dir.clone()).map_err(std::io::Error::other)?;
    let (link_control_tx, link_control_rx) = mpsc::unbounded_channel::<Control>();
    let (link_events_tx, _) = broadcast::channel::<ServerMessage>(128);
    let initial = state::load_links(&dir);
    let initial_devices: Vec<DeviceInfo> = initial
        .iter()
        .map(|link| DeviceInfo {
            link_id: link.link_id,
            pairing_id: link.credentials.pairing_id.clone(),
            name: link
                .custom_device_name
                .clone()
                .or_else(|| link.device_name.clone()),
            name_custom: link.custom_device_name.is_some(),
            model: link.device_model.clone(),
            os: link.os_name.clone(),
            os_version: link.os_version.clone(),
            alias: link.alias.clone(),
            state: DeviceState::Reconnecting,
            phase: Default::default(),
            reconnect_attempts: 0,
            last_connected_at_ms: None,
            last_failure: None,
            transport: None,
            latency_ms: None,
            latency_at_ms: None,
        })
        .collect();
    let (devices_tx, devices_rx) = watch::channel(initial_devices);
    let (host_name_tx, host_name_rx) = watch::channel(crate::host_name::current(&dir));
    let identity = state::load_identity(&dir)
        .map_err(std::io::Error::other)?
        .identity;
    let (direct_tx, direct_rx) = mpsc::unbounded_channel();
    let direct = DirectHub::new(identity, &initial, direct_tx);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let lan_task = spawn_lan_manager(
        direct.clone(),
        configured_port(),
        engine.subscribe(),
        shutdown_rx.clone(),
    );
    let link_task = tokio::spawn(crate::link::run_host(
        dir.clone(),
        initial,
        Channels {
            out: link_events_tx.clone(),
            control: link_control_rx,
            engine: engine.clone(),
            direct,
            direct_events: Some(direct_rx),
            devices: devices_tx,
            host_name: host_name_rx,
        },
    ));
    let shared = Shared {
        dir: dir.clone(),
        token: Arc::new(token),
        engine,
        link_control: link_control_tx,
        link_events: link_events_tx,
        devices: devices_rx,
        host_name: host_name_tx,
        shutdown: shutdown_tx.clone(),
    };
    let mut shutdown_watch = shutdown_rx.clone();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            // A dead engine cannot serve calls. Release the endpoint and instance
            // lock so the next desktop connection can start a healthy daemon.
            _ = shared.engine.closed() => break,
            changed = shutdown_watch.changed() => {
                if changed.is_err() || *shutdown_watch.borrow() { break; }
            },
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue; };
                let shared = shared.clone();
                let shutdown_rx = shutdown_rx.clone();
                tokio::spawn(async move {
                    if let Err(error) = handle_connection(stream, shared, shutdown_rx).await {
                        eprintln!("peno-daemon: local connection ended: {error}");
                    }
                });
            }
        }
    }
    let _ = shutdown_tx.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(2), lan_task).await;
    link_task.abort();
    let _ = std::fs::remove_file(endpoint_path(&dir));
    let _ = tokio::time::timeout(Duration::from_secs(2), shared.engine.flush_save()).await;
    Ok(())
}

/// Serialize daemon startup for one state directory: a second instance waits
/// briefly for a shutting-down predecessor, then exits without touching the
/// endpoint file.
async fn acquire_instance_lock(dir: &std::path::Path) -> std::io::Result<Option<std::fs::File>> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("daemon.lock"))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
}

async fn handle_connection(
    stream: TcpStream,
    shared: Shared,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let first = tokio::time::timeout(
        Duration::from_secs(5),
        read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES),
    )
    .await
    .map_err(|_| "hello timed out".to_owned())?
    .map_err(|error| error.to_string())?;
    let Some(line) = first else {
        return Err("connection closed".to_owned());
    };
    match serde_json::from_str::<DesktopMessage>(&line) {
        Ok(DesktopMessage::Hello { token }) if token == *shared.token => {}
        _ => return Err("unauthorized".to_owned()),
    }
    let saved = state::load_links(&shared.dir).into_iter().last();
    let welcome = ServerMessage::Welcome {
        saved_address: saved.as_ref().map(|saved| saved.credentials.url.clone()),
        build: Some(BUILD_ID.to_owned()),
    };
    // Non-snapshot messages use a bounded channel and are never silently dropped.
    // Snapshots go through a watch slot so pending State frames coalesce to the
    // newest snapshot instead of queueing unboundedly for a slow client.
    let (out_tx, mut out_rx) = mpsc::channel::<ServerOut>(64);
    let (state_out_tx, mut state_out_rx) =
        watch::channel::<Option<Arc<crate::state::snapshot::StateSnapshot>>>(None);
    out_tx
        .send(welcome.into())
        .await
        .map_err(|_| "writer closed".to_owned())?;
    let mut devices_rx = shared.devices.clone();
    let initial_devices = devices_rx.borrow_and_update().clone();
    out_tx
        .send(
            ServerMessage::Devices {
                devices: initial_devices,
            }
            .into(),
        )
        .await
        .map_err(|_| "writer closed".to_owned())?;
    let write_task = tokio::spawn(async move {
        let mut state_open = true;
        loop {
            tokio::select! {
                biased;
                message = out_rx.recv() => {
                    let Some(message) = message else { break; };
                    if let Err(error) = write_out(&mut writer, &message).await {
                        eprintln!("peno-daemon: failed to write local frame: {error}");
                        break;
                    }
                }
                changed = state_out_rx.changed(), if state_open => {
                    if changed.is_err() {
                        state_open = false;
                        continue;
                    }
                    let snapshot = state_out_rx.borrow_and_update().clone();
                    if let Some(snapshot) = snapshot
                        && let Err(error) = write_out(&mut writer, &ServerOut::State(snapshot)).await
                    {
                        eprintln!("peno-daemon: failed to write local frame: {error}");
                        break;
                    }
                }
            }
        }
    });
    let mut snaps = shared.engine.subscribe();
    let mut link_rx = shared.link_events.subscribe();
    let mut subscribed = false;
    let mut last_rpc_snapshot: Option<Arc<StateSnapshot>> = None;
    loop {
        tokio::select! {
            biased;
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() { break; }
            }
            next = read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES) => match next {
                Ok(Some(line)) => match serde_json::from_str::<DesktopMessage>(&line) {
                    Ok(DesktopMessage::Subscribe) => {
                        subscribed = true;
                        if let Some(snapshot) = snaps.borrow_and_update().clone()
                            && state_out_tx.send(Some(snapshot)).is_err()
                        {
                            break;
                        }
                    }
                    Ok(DesktopMessage::Environment { mut vars }) => {
                        // Store child-process environment overrides in shared
                        // memory only; never mutate the daemon's own process env.
                        sync_environment_path(&mut vars);
                        crate::env_overrides::replace(vars);
                    }
                    Ok(DesktopMessage::Shutdown) => {
                        let _ = shared.shutdown.send(true);
                        break;
                    }
                    Ok(DesktopMessage::Call { id, method, args }) => {
                        let Some(reply) = shared.engine.call(method, args).await else {
                            break;
                        };
                        // Mark the watch update as seen so this connection does
                        // not also receive the same snapshot as a State frame.
                        let same_broadcast = {
                            let latest_watch = snaps.borrow();
                            latest_watch
                                .as_ref()
                                .is_some_and(|cur| Arc::ptr_eq(cur, &reply.snapshot))
                        };
                        if same_broadcast
                            && let Some(current) = snaps.borrow_and_update().clone()
                        {
                            state_out_tx.send_if_modified(|slot| {
                                if slot.is_some() {
                                    *slot = Some(current);
                                    true
                                } else {
                                    false
                                }
                            });
                        }
                        let result = reply.result;
                        let snapshot =
                            dedupe_rpc_snapshot(&mut last_rpc_snapshot, reply.snapshot);
                        if out_tx
                            .send(ServerOut::CallResult {
                                id,
                                result,
                                snapshot,
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(DesktopMessage::Begin { address }) => {
                        let _ = shared.link_control.send(Control::Begin { address });
                    }
                    Ok(DesktopMessage::Confirm) => { let _ = shared.link_control.send(Control::Confirm); }
                    Ok(DesktopMessage::Forget) => { let _ = shared.link_control.send(Control::Forget); }
                    Ok(DesktopMessage::ForgetDevice { link_id }) => {
                        let _ = shared.link_control.send(Control::ForgetDevice { link_id });
                    }
                    Ok(DesktopMessage::SetAlias { link_id, alias }) => {
                        let _ = shared.link_control.send(Control::SetAlias { link_id, alias });
                    }
                    Ok(DesktopMessage::SetHostName { name }) => {
                        let next = crate::host_name::resolve(name.as_deref());
                        shared.host_name.send_if_modified(|current| {
                            if *current == next {
                                false
                            } else {
                                *current = next;
                                true
                            }
                        });
                    }
                    Ok(DesktopMessage::RetryDevice { link_id }) => {
                        let _ = shared.link_control.send(Control::RetryDevice { link_id });
                    }
                    Ok(DesktopMessage::Reply { id: _, view }) => {
                        // Legacy desktop bridge frame; the daemon now dispatches mobile commands.
                        let _ = view;
                    }
                    Ok(DesktopMessage::Snapshot { view: _ }) => {}
                    Ok(DesktopMessage::Hello { .. }) => {}
                    Err(_) => break,
                },
                _ => break,
            },
            changed = devices_rx.changed() => {
                if changed.is_err() { continue; }
                let devices = devices_rx.borrow_and_update().clone();
                if out_tx.send(ServerMessage::Devices { devices }.into()).await.is_err() { break; }
            }
            changed = snaps.changed(), if subscribed => {
                if changed.is_err() { break; }
                let snapshot = snaps.borrow_and_update().clone();
                if let Some(snapshot) = snapshot
                    && state_out_tx.send(Some(snapshot)).is_err()
                {
                    break;
                }
            }
            event = link_rx.recv() => match event {
                Ok(message) => {
                    if out_tx.send(message.into()).await.is_err() { break; }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }
    drop(out_tx);
    drop(state_out_tx);
    let mut writer_handle = write_task;
    if tokio::time::timeout(Duration::from_secs(2), &mut writer_handle)
        .await
        .is_err()
    {
        writer_handle.abort();
    }
    Ok(())
}

// Keep the legacy View type referenced for old frame decoding.
#[allow(dead_code)]
fn _legacy_view(_: View) {}

/// A GUI-launched desktop app syncs a minimal PATH (`/usr/bin:/bin` on
/// macOS) to the daemon. Keep the daemon's own PATH entries and the common
/// install directories so provider CLIs and their interpreters stay runnable.
fn sync_environment_path(vars: &mut std::collections::HashMap<String, String>) {
    let Some(key) = vars
        .keys()
        .find(|key| key.eq_ignore_ascii_case("PATH"))
        .cloned()
    else {
        return;
    };
    let Some(incoming) = vars.get(&key) else {
        return;
    };
    let mut base: Vec<PathBuf> = std::env::split_paths(std::ffi::OsStr::new(incoming)).collect();
    if let Some(current) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&current) {
            if !dir.as_os_str().is_empty() && !base.contains(&dir) {
                base.push(dir);
            }
        }
    }
    let path = crate::agent::detect::child_path_with(&base);
    // Windows often spells the environment key `Path`. Store the same key
    // that provider detection queries in the case-sensitive override map.
    #[cfg(windows)]
    let key = {
        vars.remove(&key);
        "PATH".to_owned()
    };
    vars.insert(key, path.to_string_lossy().into_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn borrowed_snapshot_frames_keep_the_server_message_wire_shape() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let snapshot = Arc::new(crate::state::Store::new().snapshot());
                let borrowed = StateFrameRef {
                    kind: "state",
                    snapshot: &snapshot,
                };
                let leaked = ServerMessage::State {
                    snapshot: (*snapshot).clone(),
                };
                assert_eq!(
                    serde_json::to_value(&borrowed).unwrap(),
                    serde_json::to_value(&leaked).unwrap()
                );
                let result: Result<Value, String> = Ok(serde_json::json!({"ok": true}));
                let borrowed = CallResultFrameRef {
                    kind: "call_result",
                    id: 7,
                    result: &result,
                    snapshot: Some(&snapshot),
                };
                let leaked = ServerMessage::CallResult {
                    id: 7,
                    result: result.clone(),
                    snapshot: Some((*snapshot).clone()),
                };
                assert_eq!(
                    serde_json::to_value(&borrowed).unwrap(),
                    serde_json::to_value(&leaked).unwrap()
                );
                let borrowed = CallResultFrameRef {
                    kind: "call_result",
                    id: 8,
                    result: &result,
                    snapshot: None,
                };
                let leaked = ServerMessage::CallResult {
                    id: 8,
                    result: result.clone(),
                    snapshot: None,
                };
                assert_eq!(
                    serde_json::to_value(&borrowed).unwrap(),
                    serde_json::to_value(&leaked).unwrap()
                );
            })
            .await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn repeated_rpc_replies_omit_the_same_snapshot_object() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let first = Arc::new(crate::state::Store::new().snapshot());
                let second = Arc::new(crate::state::Store::new().snapshot());
                let mut last = None;
                assert!(Arc::ptr_eq(
                    &dedupe_rpc_snapshot(&mut last, first.clone()).unwrap(),
                    &first
                ));
                assert!(dedupe_rpc_snapshot(&mut last, first).is_none());
                assert!(Arc::ptr_eq(
                    &dedupe_rpc_snapshot(&mut last, second.clone()).unwrap(),
                    &second
                ));
                assert!(dedupe_rpc_snapshot(&mut last, second).is_none());
            })
            .await;
    }

    #[cfg(windows)]
    #[test]
    fn windows_environment_sync_normalizes_path_key_and_skips_relative_entries() {
        let mut vars =
            std::collections::HashMap::from([("Path".to_owned(), r"C:\Tools;.;bin".to_owned())]);
        sync_environment_path(&mut vars);
        assert!(!vars.contains_key("Path"));
        let entries: Vec<_> = std::env::split_paths(&vars["PATH"]).collect();
        assert_eq!(entries.first(), Some(&PathBuf::from(r"C:\Tools")));
        assert!(entries.iter().all(|entry| entry.is_absolute()));
    }

    #[cfg(unix)]
    #[test]
    fn environment_sync_keeps_search_dirs_on_minimal_gui_path() {
        let mut vars =
            std::collections::HashMap::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())]);
        sync_environment_path(&mut vars);
        let path = vars.get("PATH").expect("PATH preserved");
        let entries: Vec<PathBuf> = std::env::split_paths(std::ffi::OsStr::new(path)).collect();
        assert_eq!(entries.first(), Some(&PathBuf::from("/usr/bin")));
        assert!(
            entries.contains(&PathBuf::from("/opt/homebrew/bin")),
            "{path}"
        );
        assert!(entries.contains(&PathBuf::from("/usr/local/bin")), "{path}");
    }
}
