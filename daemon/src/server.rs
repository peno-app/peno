//! Loopback TCP server for the local desktop bridge.

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use native_agent_protocol::app::View;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};

use crate::link::{Channels, Control, Reply};
use crate::local::{
    DesktopMessage, Endpoint, ServerMessage, endpoint_path, random_token, send_line, write_endpoint,
};
use crate::state;

struct Shared {
    dir: PathBuf,
    token: String,
    active: Mutex<Option<oneshot::Sender<()>>>,
}

pub async fn serve(dir: PathBuf) -> std::io::Result<()> {
    serve_until(dir, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}

pub async fn serve_until<S: Future<Output = ()>>(dir: PathBuf, shutdown: S) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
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
    let shared = Arc::new(Shared {
        dir: dir.clone(),
        token,
        active: Mutex::new(None),
    });
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue; };
                let shared = shared.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(stream, shared).await;
                });
            }
        }
    }
    let _ = std::fs::remove_file(endpoint_path(&dir));
    Ok(())
}

async fn handle_connection(stream: TcpStream, shared: Arc<Shared>) -> Result<(), String> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let first = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
        .await
        .map_err(|_| "hello timed out".to_owned())?
        .map_err(|error| error.to_string())?;
    let Some(line) = first else {
        return Err("connection closed".to_owned());
    };
    match serde_json::from_str::<DesktopMessage>(&line) {
        Ok(DesktopMessage::Hello { token }) if token == shared.token => {}
        _ => return Err("unauthorized".to_owned()),
    }
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
    {
        let mut active = shared
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(previous) = active.replace(shutdown_tx) {
            let _ = previous.send(());
        }
    }
    let saved = state::load_saved_link(&shared.dir);
    let welcome = ServerMessage::Welcome {
        saved_workspace: saved.as_ref().map(|saved| saved.workspace.clone()),
        saved_workspace_name: saved.as_ref().map(|saved| saved.workspace_name.clone()),
        saved_address: saved.as_ref().map(|saved| saved.credentials.url.clone()),
    };
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ServerMessage>();
    let _ = out_tx.send(welcome);
    let write_task = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            if send_line(&mut writer, &message).await.is_err() {
                break;
            }
        }
    });
    let (control_tx, control_rx) = mpsc::unbounded_channel::<Control>();
    let (reply_tx, reply_rx) = mpsc::unbounded_channel::<Reply>();
    let (snapshot_tx, snapshot_rx) = watch::channel::<Option<View>>(None);
    let supervisor = tokio::spawn(crate::link::run_host(
        shared.dir.clone(),
        saved,
        Channels {
            out: out_tx.clone(),
            control: control_rx,
            replies: reply_rx,
            snapshots: snapshot_rx,
        },
    ));
    loop {
        tokio::select! {
            _ = &mut shutdown_rx => break,
            next = lines.next_line() => match next {
                Ok(Some(line)) => match serde_json::from_str::<DesktopMessage>(&line) {
                    Ok(DesktopMessage::Begin { address, workspace, workspace_name }) => {
                        let _ = control_tx.send(Control::Begin { address, workspace, workspace_name });
                    }
                    Ok(DesktopMessage::Attach { workspace, workspace_name }) => {
                        let _ = control_tx.send(Control::Attach { workspace, workspace_name });
                    }
                    Ok(DesktopMessage::Switch { workspace, workspace_name }) => {
                        let _ = control_tx.send(Control::Switch { workspace, workspace_name });
                    }
                    Ok(DesktopMessage::Confirm) => { let _ = control_tx.send(Control::Confirm); }
                    Ok(DesktopMessage::Forget) => { let _ = control_tx.send(Control::Forget); }
                    Ok(DesktopMessage::Reply { id, view }) => {
                        let _ = reply_tx.send(Reply { id, view });
                    }
                    Ok(DesktopMessage::Snapshot { view }) => {
                        let _ = snapshot_tx.send(Some(view));
                    }
                    Ok(DesktopMessage::Hello { .. }) => {}
                    Err(_) => break,
                },
                _ => break,
            }
        }
    }
    drop(control_tx);
    drop(reply_tx);
    drop(snapshot_tx);
    drop(out_tx);
    let _ = supervisor.await;
    let _ = write_task.await;
    Ok(())
}
