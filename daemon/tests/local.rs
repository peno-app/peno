use std::path::PathBuf;
use std::time::Duration;

use peno_daemon::local::{
    DesktopMessage, ServerMessage, read_endpoint, send_line,
};
use peno_daemon::state::{SavedLink, load_saved_link, save_saved_link};
use peno_relay_probe::sessions::Credentials;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nsh-daemon-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn sample_link() -> SavedLink {
    SavedLink {
        workspace: "/example/project".into(),
        workspace_name: "project".into(),
        credentials: Credentials {
            url: "ws://127.0.0.1:1/v1/ws".into(),
            device_id: "host_01".into(),
            token: "token".into(),
            private_key: "private".into(),
            public_key: "public".into(),
            pairing_id: "pair_01".into(),
            peer_id: "mobile_01".into(),
            peer_key: "peer".into(),
            secret: "secret".into(),
        },
    }
}

#[test]
fn saved_link_round_trips_and_clears() {
    let dir = temp_dir("state");
    save_saved_link(&dir, Some(&sample_link())).unwrap();
    assert_eq!(load_saved_link(&dir), Some(sample_link()));
    save_saved_link(&dir, None).unwrap();
    assert_eq!(load_saved_link(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_bridge_authenticates_and_reports_saved_workspace() {
    let dir = temp_dir("bridge");
    save_saved_link(&dir, Some(&sample_link())).unwrap();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let server = tokio::spawn(peno_daemon::server::serve_until(
        dir.clone(),
        async move {
            let _ = shutdown_rx.await;
        },
    ));
    let mut endpoint = None;
    for _ in 0..100 {
        if let Some(found) = read_endpoint(&dir) {
            endpoint = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let endpoint = endpoint.expect("endpoint file");
    let address = ("127.0.0.1", endpoint.port);

    let stream = TcpStream::connect(address).await.unwrap();
    let (reader, mut writer) = stream.into_split();
    send_line(&mut writer, &DesktopMessage::Hello { token: "wrong".into() })
        .await
        .unwrap();
    let mut lines = BufReader::new(reader).lines();
    assert!(lines.next_line().await.unwrap().is_none());

    let stream = TcpStream::connect(address).await.unwrap();
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    send_line(
        &mut writer,
        &DesktopMessage::Hello {
            token: endpoint.token.clone(),
        },
    )
    .await
    .unwrap();
    let line = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let message: ServerMessage = serde_json::from_str(&line).unwrap();
    assert_eq!(
        message,
        ServerMessage::Welcome {
            saved_workspace: Some("/example/project".into()),
            saved_workspace_name: Some("project".into()),
            saved_address: Some("ws://127.0.0.1:1/v1/ws".into()),
        }
    );

    send_line(&mut writer, &DesktopMessage::Forget).await.unwrap();
    let line = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let message: ServerMessage = serde_json::from_str(&line).unwrap();
    assert!(matches!(
        message,
        ServerMessage::Status {
            status: peno_daemon::local::HostStatus::Off
        }
    ));
    assert_eq!(load_saved_link(&dir), None);

    drop(writer);
    drop(lines);
    let _ = shutdown_tx.send(());
    let _ = server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn second_daemon_for_same_dir_leaves_the_endpoint_alone() {
    let dir = temp_dir("single-instance");
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let first = tokio::spawn(peno_daemon::server::serve_until(
        dir.clone(),
        async move {
            let _ = shutdown_rx.await;
        },
    ));
    let mut endpoint = None;
    for _ in 0..100 {
        if let Some(found) = read_endpoint(&dir) {
            endpoint = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let endpoint = endpoint.expect("endpoint file");

    tokio::time::timeout(
        Duration::from_secs(4),
        peno_daemon::server::serve_until(dir.clone(), std::future::pending::<()>()),
    )
    .await
    .expect("second daemon exits")
    .expect("second daemon returns cleanly");
    assert_eq!(read_endpoint(&dir), Some(endpoint));

    let _ = shutdown_tx.send(());
    let _ = first.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
