mod common;

use std::path::PathBuf;
use std::time::Duration;

use peno_daemon::local::{DesktopMessage, ServerMessage, read_endpoint, send_line};
use peno_daemon::state::{LinkRecord, load_identity, load_links, save_links};
use peno_link::app::{Command, Query, View};
use peno_link::{Credentials, Identity};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};

fn temp_dir(tag: &str) -> common::TestTemp {
    common::temp_dir(&format!("daemon-{tag}"))
}

async fn recv_update(phone: &mut peno_link::Phone) -> peno_protocol::app::Update {
    timeout(Duration::from_secs(10), async {
        loop {
            match phone.recv_event().await {
                Ok(peno_protocol::app::HostOut::Update(update)) => return *update,
                Ok(peno_protocol::app::HostOut::Event(_)) => continue,
                Err(err) => panic!("phone link ended while waiting for update: {err:?}"),
            }
        }
    })
    .await
    .expect("phone update timed out")
}

// Tests in this file run on current-thread tokio runtimes and may hold this
// std mutex guard across `.await` points to serialize process env access.
async fn env_lock() -> tokio::sync::MutexGuard<'static, ()> {
    static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    ENV_LOCK.lock().await
}

fn sample_link() -> LinkRecord {
    LinkRecord {
        link_id: 1,
        device_name: None,
        custom_device_name: None,
        device_model: None,
        os_name: None,
        os_version: None,
        alias: None,
        credentials: Credentials {
            url: "ws://127.0.0.1:1/v2/ws".into(),
            device_id: "host_01".into(),
            token: "token".into(),
            private_key: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            public_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            pairing_id: "pair_01".into(),
            peer_id: "mobile_01".into(),
            peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            direct: Vec::new(),
            last_direct: None,
        },
    }
}

#[test]
fn legacy_welcome_without_build_decodes_as_missing_build() {
    let message: ServerMessage = serde_json::from_str(r#"{"type":"welcome"}"#).unwrap();
    assert_eq!(
        message,
        ServerMessage::Welcome {
            saved_address: None,
            build: None,
        }
    );
}

#[test]
fn host_identity_persists_and_links_round_trip() {
    let dir = temp_dir("state");
    let first = load_identity(&dir).unwrap();
    assert_eq!(load_identity(&dir).unwrap(), first);
    assert!(load_links(&dir).is_empty());
    save_links(&dir, &[sample_link()]).unwrap();
    assert_eq!(load_links(&dir), vec![sample_link()]);
    save_links(&dir, &[]).unwrap();
    assert!(load_links(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_bridge_authenticates_and_reports_saved_address() {
    let dir = temp_dir("bridge");
    save_links(&dir, &[sample_link()]).unwrap();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let server = tokio::spawn(peno_daemon::server::serve_until(
        dir.to_path_buf(),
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
    send_line(
        &mut writer,
        &DesktopMessage::Hello {
            token: "wrong".into(),
        },
    )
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
            saved_address: Some("ws://127.0.0.1:1/v2/ws".into()),
            build: Some(peno_daemon::local::BUILD_ID.into()),
        }
    );

    send_line(&mut writer, &DesktopMessage::Forget)
        .await
        .unwrap();
    let message = loop {
        let line = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let message: ServerMessage = serde_json::from_str(&line).unwrap();
        if !matches!(message, ServerMessage::Devices { .. }) {
            break message;
        }
    };
    assert!(matches!(
        message,
        ServerMessage::Status {
            status: peno_daemon::local::HostStatus::Off
        }
    ));
    assert!(load_links(&dir).is_empty());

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
        dir.to_path_buf(),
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
        peno_daemon::server::serve_until(dir.to_path_buf(), std::future::pending::<()>()),
    )
    .await
    .expect("second daemon exits")
    .expect("second daemon returns cleanly");
    assert_eq!(read_endpoint(&dir), Some(endpoint));

    let _ = shutdown_tx.send(());
    let _ = first.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

type DesktopLines = Lines<BufReader<OwnedReadHalf>>;

async fn start_server(
    dir: PathBuf,
) -> (
    oneshot::Sender<()>,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    let (shutdown, rx) = oneshot::channel();
    let server = tokio::spawn(peno_daemon::server::serve_until(dir, async move {
        let _ = rx.await;
    }));
    (shutdown, server)
}

async fn connect_desktop(dir: &std::path::Path) -> (OwnedWriteHalf, DesktopLines, ServerMessage) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let endpoint = loop {
        if let Some(endpoint) = read_endpoint(dir) {
            break endpoint;
        }
        assert!(Instant::now() < deadline, "daemon endpoint was not written");
        sleep(Duration::from_millis(20)).await;
    };
    let stream = TcpStream::connect(("127.0.0.1", endpoint.port))
        .await
        .unwrap();
    let (reader, mut writer) = stream.into_split();
    send_line(
        &mut writer,
        &DesktopMessage::Hello {
            token: endpoint.token,
        },
    )
    .await
    .unwrap();
    let mut lines = BufReader::new(reader).lines();
    let line = timeout(Duration::from_secs(5), lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let welcome = serde_json::from_str(&line).unwrap();
    (writer, lines, welcome)
}

async fn read_desktop(lines: &mut DesktopLines) -> ServerMessage {
    let line = timeout(Duration::from_secs(15), lines.next_line())
        .await
        .expect("daemon reply timed out")
        .expect("daemon closed local IPC")
        .expect("missing daemon reply");
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn daemon_auto_resumes_saved_link_after_restart() {
    let dir = temp_dir("restart-link");
    let relay = "ws://127.0.0.1:8080/v2/ws";
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: relay.into(),
        },
    )
    .await
    .unwrap();
    let invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Verify { .. } => {
                send_line(&mut desktop, &DesktopMessage::Confirm)
                    .await
                    .unwrap();
            }
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&invitation, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Verify { .. } => {
                send_line(&mut desktop, &DesktopMessage::Confirm)
                    .await
                    .unwrap();
                break;
            }
            ServerMessage::Status { .. }
            | ServerMessage::Invitation { .. }
            | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    let (mut paired, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    paired
        .send(&Query {
            id: 1,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    let reply = loop {
        let update = recv_update(&mut paired).await;
        if update.reply == 1 {
            break update;
        }
    };
    assert!(matches!(reply.view, View::Workspaces { .. }));

    drop(paired);
    let _ = desktop.shutdown().await;
    drop(lines);
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    sleep(Duration::from_millis(100)).await;

    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, lines, welcome) = connect_desktop(&dir).await;
    match welcome {
        ServerMessage::Welcome {
            saved_address,
            build,
        } => {
            assert_eq!(saved_address.as_deref(), Some(relay));
            assert_eq!(build.as_deref(), Some(peno_daemon::local::BUILD_ID));
        }
        other => panic!("unexpected welcome: {other:?}"),
    }

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut resumed = loop {
        match peno_link::phone_resume(&credentials).await {
            Ok(link) => break link,
            Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(500)).await,
            Err(err) => panic!("phone did not resume after daemon restart: {err:?}"),
        }
    };
    resumed
        .send(&Query {
            id: 2,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    let reply = loop {
        let update = recv_update(&mut resumed).await;
        if update.reply == 2 {
            break update;
        }
    };
    assert!(matches!(reply.view, View::Workspaces { .. }));

    resumed.unpair().await;
    drop(resumed);
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

async fn call_desktop(
    desktop: &mut OwnedWriteHalf,
    lines: &mut DesktopLines,
    id: u64,
    method: &str,
    args: serde_json::Value,
) -> peno_daemon::state::snapshot::StateSnapshot {
    send_line(
        desktop,
        &DesktopMessage::Call {
            id,
            method: method.into(),
            args,
        },
    )
    .await
    .unwrap();
    loop {
        match read_desktop(lines).await {
            ServerMessage::CallResult {
                id: got,
                result,
                snapshot,
            } if got == id => {
                result.unwrap();
                return snapshot.expect("first RPC carries snapshot");
            }
            ServerMessage::CallResult { .. }
            | ServerMessage::State { .. }
            | ServerMessage::Status { .. }
            | ServerMessage::Invitation { .. }
            | ServerMessage::Devices { .. }
            | ServerMessage::Verify { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
}

#[tokio::test]
async fn lan_direct_pair_resume_and_revoke() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let dir = temp_dir("lan-direct");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;

    let snapshot = call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    assert!(snapshot.lan_access);

    send_line(
        &mut desktop,
        &DesktopMessage::SetHostName {
            name: Some("Studio Mac".into()),
        },
    )
    .await
    .unwrap();
    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: String::new(),
        },
    )
    .await
    .unwrap();
    let invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let invite = peno_link::invite::parse(&invitation).unwrap();
    assert!(invite.relay.is_none());
    assert!(!invite.direct.is_empty());
    assert!(invite.direct.len() <= peno_link::link::MAX_DIRECT_ENDPOINTS);

    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&invitation, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Verify { .. } => {
                send_line(&mut desktop, &DesktopMessage::Confirm)
                    .await
                    .unwrap();
                break;
            }
            ServerMessage::Status { .. }
            | ServerMessage::Invitation { .. }
            | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    let (mut paired, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(credentials.url.is_empty());
    assert!(credentials.token.is_empty());
    assert!(credentials.last_direct.is_some());
    assert_eq!(credentials.direct, invite.direct);

    let host_name = timeout(Duration::from_secs(5), async {
        loop {
            match paired.recv_event().await.unwrap() {
                peno_protocol::app::HostOut::Event(peno_protocol::app::HostEvent::HostName {
                    name,
                }) => break name,
                _ => continue,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(host_name, "Studio Mac");

    paired
        .send_aux(&peno_protocol::app::PhoneFrame::DeviceInfo {
            name: "Work iPhone".into(),
            model: Some("iPhone".into()),
            os: Some("iOS".into()),
            os_version: Some("18.1".into()),
        })
        .await
        .unwrap();

    paired
        .send(&Query {
            id: 1,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    let reply = loop {
        let update = recv_update(&mut paired).await;
        if update.reply == 1 {
            break update;
        }
    };
    assert!(matches!(reply.view, View::Workspaces { .. }));

    let identified = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .iter()
                    .any(|device| device.model.as_deref() == Some("iPhone"))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(identified[0].name.as_deref(), Some("Work iPhone"));
    assert!(!identified[0].name_custom);
    assert_eq!(identified[0].os.as_deref(), Some("iOS"));
    assert_eq!(identified[0].os_version.as_deref(), Some("18.1"));

    send_line(
        &mut desktop,
        &DesktopMessage::SetHostName {
            name: Some("Renamed Mac".into()),
        },
    )
    .await
    .unwrap();
    let renamed = timeout(Duration::from_secs(5), async {
        loop {
            match paired.recv_event().await.unwrap() {
                peno_protocol::app::HostOut::Event(peno_protocol::app::HostEvent::HostName {
                    name,
                }) => break name,
                _ => continue,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(renamed, "Renamed Mac");

    send_line(&mut desktop, &DesktopMessage::SetHostName { name: None })
        .await
        .unwrap();
    let detected = timeout(Duration::from_secs(5), async {
        loop {
            match paired.recv_event().await.unwrap() {
                peno_protocol::app::HostOut::Event(peno_protocol::app::HostEvent::HostName {
                    name,
                }) => break name,
                _ => continue,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(detected, peno_daemon::host_name::resolve(None));

    use peno_protocol::app::{HostEvent, HostOut, PhoneFrame};
    paired
        .send_aux(&PhoneFrame::SetDeviceName {
            name: Some("Studio Phone".into()),
        })
        .await
        .unwrap();
    let custom = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .first()
                    .is_some_and(|device| device.name.as_deref() == Some("Studio Phone"))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert!(custom[0].name_custom);
    assert_eq!(
        load_links(&dir)[0].custom_device_name.as_deref(),
        Some("Studio Phone")
    );
    assert_eq!(
        load_links(&dir)[0].device_name.as_deref(),
        Some("Work iPhone")
    );

    paired
        .send_aux(&PhoneFrame::SetDeviceName {
            name: Some("Travel Phone".into()),
        })
        .await
        .unwrap();
    let renamed = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .first()
                    .is_some_and(|device| device.name.as_deref() == Some("Travel Phone"))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert!(renamed[0].name_custom);

    paired
        .send_aux(&PhoneFrame::SetDeviceName { name: None })
        .await
        .unwrap();
    let cleared = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .first()
                    .is_some_and(|device| device.name.as_deref() == Some("Work iPhone"))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert!(!cleared[0].name_custom);
    assert!(load_links(&dir)[0].custom_device_name.is_none());

    paired.send_aux(&PhoneFrame::Ping { id: 1 }).await.unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            match paired.recv_event().await.unwrap() {
                HostOut::Event(HostEvent::Pong { id: 1 }) => break,
                _ => continue,
            }
        }
    })
    .await
    .expect("host must answer ping without waiting for the engine");
    paired
        .send_aux(&PhoneFrame::LatencyReport { rtt_ms: 12 })
        .await
        .unwrap();
    let measured = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .first()
                    .is_some_and(|device| device.latency_ms == Some(12))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert!(measured[0].latency_at_ms.is_some());
    paired
        .send_aux(&PhoneFrame::LatencyReport {
            rtt_ms: peno_protocol::app::MAX_LATENCY_MS + 1,
        })
        .await
        .unwrap();
    paired
        .send_aux(&PhoneFrame::LatencyReport { rtt_ms: 24 })
        .await
        .unwrap();
    let updated = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .first()
                    .is_some_and(|device| device.latency_ms == Some(24))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(updated[0].latency_ms, Some(24));

    send_line(
        &mut desktop,
        &DesktopMessage::SetAlias {
            link_id: 1,
            alias: Some("Desk iPhone".into()),
        },
    )
    .await
    .unwrap();
    let aliased = timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices
                    .iter()
                    .any(|device| device.alias.as_deref() == Some("Desk iPhone"))
            {
                break devices;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(aliased[0].phase, peno_daemon::local::DevicePhase::Connected);
    assert_eq!(aliased[0].transport.as_deref(), Some("direct"));
    assert!(aliased[0].last_connected_at_ms.is_some());
    assert_eq!(load_links(&dir)[0].alias.as_deref(), Some("Desk iPhone"));
    assert_eq!(load_links(&dir)[0].device_model.as_deref(), Some("iPhone"));
    assert_eq!(load_links(&dir)[0].os_name.as_deref(), Some("iOS"));
    assert_eq!(load_links(&dir)[0].os_version.as_deref(), Some("18.1"));

    send_line(
        &mut desktop,
        &DesktopMessage::SetAlias {
            link_id: 1,
            alias: None,
        },
    )
    .await
    .unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            if let ServerMessage::Devices { devices } = read_desktop(&mut lines).await
                && devices.iter().all(|device| device.alias.is_none())
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert!(load_links(&dir)[0].alias.is_none());

    drop(paired);
    let resumed = timeout(Duration::from_secs(10), async {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match peno_link::phone_resume(&credentials).await {
                Ok(phone) => break phone,
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(100)).await,
                Err(error) => panic!("direct resume failed: {error:?}"),
            }
        }
    })
    .await
    .unwrap();
    let mut resumed = resumed;
    resumed
        .send(&Query {
            id: 2,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    let reply = loop {
        let update = recv_update(&mut resumed).await;
        if update.reply == 2 {
            break update;
        }
    };
    assert!(matches!(reply.view, View::Workspaces { .. }));

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    assert!(load_links(&dir).is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    let closed = loop {
        if Instant::now() >= deadline {
            break false;
        }
        match timeout(
            deadline.saturating_duration_since(Instant::now()),
            resumed.recv_event(),
        )
        .await
        {
            Ok(Err(_)) => break true,
            Ok(Ok(_)) => continue,
            Err(_) => break false,
        }
    };
    assert!(closed, "revocation must close the active direct session");
    drop(resumed);
    let attempts = timeout(Duration::from_secs(8), async {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match peno_link::phone_resume(&credentials).await {
                Ok(phone) => break Some(phone),
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(150)).await,
                Err(_) => break None,
            }
        }
    })
    .await
    .unwrap();
    assert!(
        attempts.is_none(),
        "revoked pairing must reject direct resume"
    );

    let snapshot = call_desktop(
        &mut desktop,
        &mut lines,
        2,
        "set_lan_access",
        serde_json::json!({ "enabled": false }),
    )
    .await;
    assert!(!snapshot.lan_access);
    sleep(Duration::from_millis(200)).await;
    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: String::new(),
        },
    )
    .await
    .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status:
                    peno_daemon::local::HostStatus::Failed {
                        failure: peno_daemon::local::FailureKind::Address,
                    },
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }

    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn lan_direct_phone_unpair_removes_desktop_link() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let dir = temp_dir("lan-direct-unpair");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    let snapshot = call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    assert!(snapshot.lan_access);

    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: String::new(),
        },
    )
    .await
    .unwrap();
    let invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let (mut phone, credentials) =
        pair_phone(&mut desktop, &mut lines, invitation, "Unpair Phone").await;
    assert!(credentials.url.is_empty());
    query_workspaces(&mut phone, 1).await;
    let device = wait_device(&mut lines, 1, "Unpair Phone").await;
    assert_eq!(device.state, peno_daemon::local::DeviceState::Online);

    phone
        .send_aux(&peno_protocol::app::PhoneFrame::Unpair {})
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match timeout(
            deadline.saturating_duration_since(Instant::now()),
            read_desktop(&mut lines),
        )
        .await
        .unwrap_or_else(|_| panic!("desktop did not report unpair"))
        {
            ServerMessage::Devices { devices } if devices.is_empty() => break,
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    assert!(load_links(&dir).is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match timeout(
            deadline.saturating_duration_since(Instant::now()),
            phone.recv_event(),
        )
        .await
        {
            Ok(Err(_)) => break,
            Ok(Ok(_)) => {}
            Err(_) => panic!("phone session must close after unpair"),
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let rejected = loop {
        match peno_link::phone_resume(&credentials).await {
            Ok(_) => break false,
            Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(150)).await,
            Err(_) => break true,
        }
    };
    assert!(rejected, "unpaired direct pairing must reject resume");
    sleep(Duration::from_millis(1200)).await;
    assert!(load_links(&dir).is_empty());

    drop(phone);
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn relay_token_persists_immediately_and_survives_unfinished_pairing() {
    use futures_util::{SinkExt, StreamExt};
    use peno_daemon::local::HostStatus;
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};
    use tokio_tungstenite::tungstenite::Message;

    // Minimal stateful relay mock: remembers registered device ids and rejects
    // duplicate registration and unknown tokens, like the production relay.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay = format!("ws://{}/v2/ws", listener.local_addr().unwrap());
    let known: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let tokens: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let acceptor = tokio::spawn({
        let known = Arc::clone(&known);
        let tokens = Arc::clone(&tokens);
        async move {
            while let Ok((stream, _)) = listener.accept().await {
                let known = Arc::clone(&known);
                let tokens = Arc::clone(&tokens);
                tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(Message::Text(text))) = ws.next().await {
                        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                        if v["type"] == "offer_register" {
                            let reply = serde_json::json!({
                                "v": 2, "type": "offer_registered",
                                "pairing_id": v["pairing_id"], "expires_at": v["expires_at"]
                            });
                            if ws
                                .send(Message::Text(reply.to_string().into()))
                                .await
                                .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        if v["type"] == "unpair" {
                            let reply = serde_json::json!({
                                "v": 2, "type": "unpaired",
                                "pairing_id": v["pairing_id"]
                            });
                            if ws
                                .send(Message::Text(reply.to_string().into()))
                                .await
                                .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        if v["type"] != "hello" {
                            continue;
                        }
                        let id = v["device_id"].as_str().unwrap_or("").to_owned();
                        let token = v["token"].as_str().unwrap_or("");
                        let reply = if !token.is_empty() {
                            if tokens.lock().unwrap().contains(token) {
                                serde_json::json!({"v": 2, "type": "welcome", "device_id": id, "role": "host", "push": false})
                            } else {
                                serde_json::json!({"v": 2, "type": "error", "error": "unauthorized"})
                            }
                        } else if known.lock().unwrap().contains(&id) {
                            serde_json::json!({"v": 2, "type": "error", "error": "device_conflict"})
                        } else {
                            known.lock().unwrap().insert(id.clone());
                            let fresh = peno_link::Offer::new().unwrap().code;
                            tokens.lock().unwrap().insert(fresh.clone());
                            serde_json::json!({"v": 2, "type": "welcome", "device_id": id, "role": "host", "push": false, "token": fresh})
                        };
                        if ws
                            .send(Message::Text(reply.to_string().into()))
                            .await
                            .is_err()
                            || reply["type"] == "error"
                        {
                            break;
                        }
                    }
                });
            }
        }
    });

    let dir = temp_dir("relay-token-persist");
    // Simulate pre-existing relay registration after a local state wipe.
    let stale_identity = Identity::generate().unwrap();
    known
        .lock()
        .unwrap()
        .insert(stale_identity.device_id.clone());
    peno_daemon::state::save_identity(
        &dir,
        &peno_daemon::state::HostIdentityState {
            identity: stale_identity.clone(),
            relay_tokens: Default::default(),
        },
    )
    .unwrap();

    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    for _ in 0..100 {
        if peno_daemon::local::read_endpoint(&dir).is_some() {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }

    // Two cancelled invitations in a row: each must publish a QR ticket and
    // persist its relay token before pairing completes.
    for round in 0..2 {
        let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
        send_line(
            &mut desktop,
            &DesktopMessage::Begin {
                address: relay.clone(),
            },
        )
        .await
        .unwrap();
        loop {
            match read_desktop(&mut lines).await {
                ServerMessage::Invitation { ticket } => {
                    assert!(ticket.starts_with("peno://pair?v=2"));
                    break;
                }
                ServerMessage::Status { status } => {
                    assert!(
                        !matches!(status, HostStatus::Failed { .. }),
                        "round {round} failed unexpectedly: {status:?}"
                    );
                }
                ServerMessage::Devices { .. } => {}
                other => panic!("unexpected daemon message: {other:?}"),
            }
        }
        let saved = load_identity(&dir).unwrap();
        let saved_token = saved.relay_tokens.get(&relay).cloned();
        assert!(
            saved_token.is_some(),
            "relay token not persisted in round {round}"
        );
        assert_ne!(saved.identity.device_id, stale_identity.device_id);
        send_line(&mut desktop, &DesktopMessage::Forget)
            .await
            .unwrap();
        loop {
            if matches!(
                read_desktop(&mut lines).await,
                ServerMessage::Status {
                    status: HostStatus::Off
                }
            ) {
                break;
            }
        }
        let _ = desktop.shutdown().await;
    }

    acceptor.abort();
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

async fn begin_lan_with_relay(
    desktop: &mut OwnedWriteHalf,
    lines: &mut DesktopLines,
    relay: &str,
) -> String {
    send_line(
        desktop,
        &DesktopMessage::Begin {
            address: relay.into(),
        },
    )
    .await
    .unwrap();
    loop {
        match read_desktop(lines).await {
            ServerMessage::Invitation { ticket } => return ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
}

async fn wait_verify_and_confirm(desktop: &mut OwnedWriteHalf, lines: &mut DesktopLines) {
    loop {
        match read_desktop(lines).await {
            ServerMessage::Verify { .. } => {
                send_line(desktop, &DesktopMessage::Confirm).await.unwrap();
                return;
            }
            ServerMessage::Status { .. }
            | ServerMessage::Invitation { .. }
            | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn direct_pairing_provisions_relay_fallback() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let relay =
        std::env::var("PENO_TEST_RELAY_URL").unwrap_or_else(|_| "ws://127.0.0.1:8080/v2/ws".into());
    let relay = relay.as_str();
    let dir = temp_dir("direct-relay-race");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    let invitation = begin_lan_with_relay(&mut desktop, &mut lines, relay).await;
    let invite = peno_link::invite::parse(&invitation).unwrap();
    assert_eq!(invite.relay.as_deref(), Some(relay));
    assert!(!invite.direct.is_empty());

    let phone_invitation = invitation.clone();
    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&phone_invitation, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    wait_verify_and_confirm(&mut desktop, &mut lines).await;
    let (mut paired, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(paired.transport(), peno_link::link::Transport::Direct);
    assert_eq!(credentials.url, relay);
    assert!(!credentials.token.is_empty());
    assert!(!credentials.direct.is_empty());
    assert!(credentials.last_direct.is_some());
    paired
        .send(&Query {
            id: 1,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    loop {
        let update = recv_update(&mut paired).await;
        if update.reply == 1 {
            break;
        }
    }
    sleep(Duration::from_millis(200)).await;
    paired
        .send(&Query {
            id: 2,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    loop {
        let update = recv_update(&mut paired).await;
        if update.reply == 2 {
            break;
        }
    }
    drop(paired);

    let links = load_links(&dir);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].credentials.url, relay);
    assert!(!links[0].credentials.token.is_empty());
    assert!(!links[0].credentials.direct.is_empty());

    // Cellular hint skips direct candidates even while LAN is reachable and resumes via relay.
    let mut cellular = timeout(Duration::from_secs(15), async {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match peno_link::phone_resume_with_hint(&credentials, false).await {
                Ok(phone) => break phone,
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(150)).await,
                Err(error) => panic!("cellular relay resume failed: {error:?}"),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(cellular.transport(), peno_link::link::Transport::Relay);
    query_workspaces(&mut cellular, 5).await;
    drop(cellular);
    sleep(Duration::from_millis(150)).await;

    // Leaving the LAN (every direct endpoint unreachable) still resumes through the relay.
    let mut remote = credentials.clone();
    remote.direct = vec!["ws://127.0.0.1:1/v2/link".into()];
    remote.last_direct = Some("ws://127.0.0.1:1/v2/link".into());
    let mut resumed = timeout(Duration::from_secs(15), async {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match peno_link::phone_resume(&remote).await {
                Ok(phone) => break phone,
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(150)).await,
                Err(error) => panic!("relay resume failed without LAN: {error:?}"),
            }
        }
    })
    .await
    .unwrap();
    query_workspaces(&mut resumed, 3).await;

    // A reachable LAN route can replace a live relay session without re-pairing.
    let mut upgraded = timeout(
        Duration::from_secs(10),
        peno_link::phone_resume_direct(&credentials),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(upgraded.transport(), peno_link::link::Transport::Direct);
    query_workspaces(&mut upgraded, 4).await;
    drop(upgraded);
    drop(resumed);
    sleep(Duration::from_millis(150)).await;

    // The invitation is single-use across both transports.
    let replay = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&invitation, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    let replay = timeout(Duration::from_secs(10), replay)
        .await
        .unwrap()
        .unwrap();
    assert!(replay.is_err(), "replayed invitation must fail");

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn unreachable_relay_falls_back_to_direct_pairing() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let relay = "ws://127.0.0.1:8080/v2/ws";
    let dir = temp_dir("relay-direct-fallback");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    let invitation = begin_lan_with_relay(&mut desktop, &mut lines, relay).await;
    let mut invite = peno_link::invite::parse(&invitation).unwrap();
    invite.relay = Some("ws://127.0.0.1:1/v2/ws".into());
    let fallback = invite.to_url().unwrap();

    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&fallback, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    wait_verify_and_confirm(&mut desktop, &mut lines).await;
    let (mut paired, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(credentials.url.is_empty());
    assert!(credentials.token.is_empty());
    assert!(credentials.last_direct.is_some());
    query_workspaces(&mut paired, 1).await;
    drop(paired);

    let links = load_links(&dir);
    assert_eq!(links.len(), 1);
    assert!(links[0].credentials.url.is_empty());
    assert!(links[0].credentials.token.is_empty());

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn unreachable_direct_candidate_falls_back_to_relay() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let relay = "ws://127.0.0.1:8080/v2/ws";
    let dir = temp_dir("direct-relay-fallback");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    let invitation = begin_lan_with_relay(&mut desktop, &mut lines, relay).await;
    let mut invite = peno_link::invite::parse(&invitation).unwrap();
    invite.direct = vec!["ws://127.0.0.1:1/v2/link".into()];
    let fallback = invite.to_url().unwrap();

    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&fallback, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    wait_verify_and_confirm(&mut desktop, &mut lines).await;
    let (mut paired, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(credentials.url, relay);
    assert!(!credentials.token.is_empty());
    paired
        .send(&Query {
            id: 1,
            command: Command::Workspaces {},
        })
        .await
        .unwrap();
    loop {
        let update = recv_update(&mut paired).await;
        if update.reply == 1 {
            break;
        }
    }
    drop(paired);

    let links = load_links(&dir);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].credentials.url, relay);
    assert!(!links[0].credentials.direct.is_empty());

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn lan_direct_falls_back_when_relay_unavailable() {
    let _env = env_lock().await;
    unsafe {
        std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
    }
    let dir = temp_dir("lan-direct-relay-fallback");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    let snapshot = call_desktop(
        &mut desktop,
        &mut lines,
        1,
        "set_lan_access",
        serde_json::json!({ "enabled": true }),
    )
    .await;
    assert!(snapshot.lan_access);

    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: "ws://127.0.0.1:1/v2/ws".into(),
        },
    )
    .await
    .unwrap();
    let invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { status } => {
                assert!(
                    !matches!(status, peno_daemon::local::HostStatus::Failed { .. }),
                    "unexpected failure while relay is unavailable: {status:?}"
                );
            }
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let invite = peno_link::invite::parse(&invitation).unwrap();
    assert!(invite.relay.is_none());
    assert!(!invite.direct.is_empty());
    assert!(invite.direct.len() <= peno_link::link::MAX_DIRECT_ENDPOINTS);

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        if matches!(
            read_desktop(&mut lines).await,
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off
            }
        ) {
            break;
        }
    }
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

async fn wait_device(
    lines: &mut DesktopLines,
    link_id: u64,
    name: &str,
) -> peno_daemon::local::DeviceInfo {
    loop {
        if let ServerMessage::Devices { devices } = read_desktop(lines).await
            && let Some(device) = devices
                .iter()
                .find(|device| device.link_id == link_id && device.name.as_deref() == Some(name))
        {
            return device.clone();
        }
    }
}

async fn pair_phone(
    desktop: &mut OwnedWriteHalf,
    lines: &mut DesktopLines,
    invitation: String,
    name: &str,
) -> (peno_link::Phone, Credentials) {
    let phone = tokio::spawn(async move {
        let identity = Identity::generate().unwrap();
        peno_link::phone_pair(&invitation, &identity, None, |_, tx| {
            let _ = tx.send(());
        })
        .await
    });
    loop {
        match read_desktop(lines).await {
            ServerMessage::Verify { .. } => {
                send_line(desktop, &DesktopMessage::Confirm).await.unwrap();
                break;
            }
            ServerMessage::Status { .. }
            | ServerMessage::Invitation { .. }
            | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    let (mut link, credentials) = timeout(Duration::from_secs(15), phone)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    link.send_aux(&peno_protocol::app::PhoneFrame::DeviceInfo {
        name: name.into(),
        model: None,
        os: None,
        os_version: None,
    })
    .await
    .unwrap();
    (link, credentials)
}

async fn query_workspaces(link: &mut peno_link::Phone, id: u64) {
    link.send(&Query {
        id,
        command: Command::Workspaces {},
    })
    .await
    .unwrap();
    loop {
        let update = recv_update(link).await;
        if update.reply == id {
            assert!(matches!(update.view, View::Workspaces { .. }));
            return;
        }
    }
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn relay_phone_unpair_removes_desktop_link() {
    let dir = temp_dir("relay-unpair");
    let relay = "ws://127.0.0.1:8080/v2/ws";
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;
    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: relay.into(),
        },
    )
    .await
    .unwrap();
    let invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let (mut phone, credentials) =
        pair_phone(&mut desktop, &mut lines, invitation, "Relay Unpair").await;
    assert!(!credentials.url.is_empty());
    query_workspaces(&mut phone, 1).await;
    let device = wait_device(&mut lines, 1, "Relay Unpair").await;
    assert_eq!(device.state, peno_daemon::local::DeviceState::Online);

    phone
        .send_aux(&peno_protocol::app::PhoneFrame::Unpair {})
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match timeout(
            deadline.saturating_duration_since(Instant::now()),
            read_desktop(&mut lines),
        )
        .await
        .unwrap_or_else(|_| panic!("desktop did not report unpair"))
        {
            ServerMessage::Devices { devices } if devices.is_empty() => break,
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    assert!(load_links(&dir).is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match timeout(
            deadline.saturating_duration_since(Instant::now()),
            phone.recv_event(),
        )
        .await
        {
            Ok(Err(_)) => break,
            Ok(Ok(_)) => {}
            Err(_) => panic!("phone session must close after unpair"),
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let rejected = loop {
        match peno_link::phone_resume(&credentials).await {
            Ok(_) => break false,
            Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(150)).await,
            Err(_) => break true,
        }
    };
    assert!(rejected, "unpaired relay pairing must reject resume");
    sleep(Duration::from_millis(1200)).await;
    assert!(load_links(&dir).is_empty());

    drop(phone);
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
async fn multiple_relay_phones_connect_concurrently_and_disconnect_individually() {
    let dir = temp_dir("multi-relay");
    let relay = "ws://127.0.0.1:8080/v2/ws";
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;

    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: relay.into(),
        },
    )
    .await
    .unwrap();
    let first_invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let (mut phone_one, _) =
        pair_phone(&mut desktop, &mut lines, first_invitation, "Phone One").await;
    query_workspaces(&mut phone_one, 1).await;
    let device = wait_device(&mut lines, 1, "Phone One").await;
    assert_eq!(device.state, peno_daemon::local::DeviceState::Online);

    send_line(
        &mut desktop,
        &DesktopMessage::Begin {
            address: relay.into(),
        },
    )
    .await
    .unwrap();
    let second_invitation = loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Invitation { ticket } => break ticket,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    };
    let (mut phone_two, _) =
        pair_phone(&mut desktop, &mut lines, second_invitation, "Phone Two").await;
    query_workspaces(&mut phone_two, 1).await;
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Devices { devices } => {
                let names: Vec<_> = devices
                    .iter()
                    .filter_map(|device| device.name.clone())
                    .collect();
                if names == vec!["Phone One".to_owned(), "Phone Two".to_owned()] {
                    break;
                }
            }
            ServerMessage::Status { .. } | ServerMessage::Invitation { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    query_workspaces(&mut phone_one, 2).await;

    send_line(&mut desktop, &DesktopMessage::ForgetDevice { link_id: 1 })
        .await
        .unwrap();
    let closed = timeout(Duration::from_secs(5), async {
        let _ = phone_one
            .send(&Query {
                id: 3,
                command: Command::Workspaces {},
            })
            .await;
        loop {
            if phone_one.recv_event().await.is_err() {
                break true;
            }
        }
    })
    .await
    .unwrap();
    assert!(closed, "disconnected phone must lose its session");
    query_workspaces(&mut phone_two, 2).await;
    assert_eq!(load_links(&dir).len(), 1);
    assert!(!load_links(&dir)[0].credentials.pairing_id.is_empty());
    let _ = wait_device(&mut lines, 2, "Phone Two").await;

    send_line(&mut desktop, &DesktopMessage::Forget)
        .await
        .unwrap();
    loop {
        match read_desktop(&mut lines).await {
            ServerMessage::Status {
                status: peno_daemon::local::HostStatus::Off,
            } => break,
            ServerMessage::Status { .. } | ServerMessage::Devices { .. } => {}
            other => panic!("unexpected daemon message: {other:?}"),
        }
    }
    assert!(load_links(&dir).is_empty());
    drop(phone_one);
    drop(phone_two);
    drop(lines);
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    server.await.unwrap().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn environment_ipc_does_not_mutate_daemon_process_env() {
    use std::collections::HashMap;

    let _env = env_lock().await;
    let original_path = std::env::var("PATH").ok();
    let original_claude_bin = std::env::var_os("NSH_CLAUDE_BIN");
    let probe_key = format!("PENO_IPC_ONLY_ENV_{}", std::process::id());
    assert!(std::env::var(&probe_key).is_err());

    struct RestoreEnv {
        path: Option<String>,
        claude_bin: Option<std::ffi::OsString>,
        key: String,
    }
    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            unsafe {
                match &self.path {
                    Some(path) => std::env::set_var("PATH", path),
                    None => std::env::remove_var("PATH"),
                }
                match &self.claude_bin {
                    Some(bin) => std::env::set_var("NSH_CLAUDE_BIN", bin),
                    None => std::env::remove_var("NSH_CLAUDE_BIN"),
                }
                std::env::remove_var(&self.key);
            }
            peno_daemon::env_overrides::replace(std::collections::HashMap::new());
        }
    }
    let _restore = RestoreEnv {
        path: original_path.clone(),
        claude_bin: original_claude_bin.clone(),
        key: probe_key.clone(),
    };

    let dir = temp_dir("env-ipc");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let (mut desktop, mut lines, _) = connect_desktop(&dir).await;

    let mut vars: HashMap<String, String> = std::env::vars().collect();
    vars.insert(probe_key.clone(), "child-only-value".into());
    vars.insert("PATH".into(), "/usr/bin:/bin".into());
    vars.insert("NSH_CLAUDE_BIN".into(), "/tmp/fake-claude-via-ipc".into());
    send_line(&mut desktop, &DesktopMessage::Environment { vars })
        .await
        .unwrap();
    send_line(
        &mut desktop,
        &DesktopMessage::Call {
            id: 77,
            method: "set_sidebar_width".into(),
            args: serde_json::json!({ "width": 321.0 }),
        },
    )
    .await
    .unwrap();
    loop {
        if let ServerMessage::CallResult { id: 77, .. } = read_desktop(&mut lines).await {
            break;
        }
    }

    assert_eq!(
        std::env::var(&probe_key),
        Err(std::env::VarError::NotPresent),
        "Environment IPC must not leak vars into daemon process env"
    );
    assert_eq!(
        std::env::var("PATH").ok(),
        original_path,
        "daemon PATH unchanged"
    );
    assert_eq!(
        std::env::var_os("NSH_CLAUDE_BIN"),
        original_claude_bin,
        "daemon NSH_CLAUDE_BIN unchanged"
    );
    assert_eq!(
        peno_daemon::agent::claude::program(),
        "/tmp/fake-claude-via-ipc",
        "provider binary resolution must still honor Environment overrides"
    );

    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    let _ = server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_tcp_disconnects_oversized_lines_before_and_after_auth() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let dir = temp_dir("oversized-line");
    let (shutdown, server) = start_server(dir.to_path_buf()).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    let endpoint = loop {
        if let Some(endpoint) = read_endpoint(&dir) {
            break endpoint;
        }
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(20)).await;
    };
    let addr = ("127.0.0.1", endpoint.port);

    // Before authentication: a 17 MiB line without newline must be rejected.
    {
        let stream = TcpStream::connect(addr).await.unwrap();
        let (mut reader, mut writer) = stream.into_split();
        let junk = vec![b'a'; 17 * 1024 * 1024];
        writer.write_all(&junk).await.unwrap();
        writer.flush().await.unwrap();
        let mut sink = [0u8; 64];
        let closed = timeout(Duration::from_secs(5), reader.read(&mut sink)).await;
        assert!(
            matches!(closed, Ok(Ok(0)) | Ok(Err(_))),
            "daemon must close pre-auth connection on oversized line: {closed:?}"
        );
    }

    // After authentication: an oversized frame must also disconnect cleanly.
    {
        let stream = TcpStream::connect(addr).await.unwrap();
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
        let welcome = timeout(Duration::from_secs(5), lines.next_line())
            .await
            .expect("welcome timed out")
            .unwrap()
            .unwrap();
        assert!(welcome.contains("welcome"));
        let pad = vec![b' '; 17 * 1024 * 1024];
        writer.write_all(&pad).await.unwrap();
        writer.flush().await.unwrap();
        // Drain any already-buffered Devices frame; the connection must close.
        let closed = timeout(Duration::from_secs(5), async {
            loop {
                match lines.next_line().await {
                    Ok(None) | Err(_) => return true,
                    Ok(Some(_)) => continue,
                }
            }
        })
        .await;
        assert_eq!(
            closed,
            Ok(true),
            "post-auth oversized line must close connection"
        );
        drop((writer, lines));
    }

    // Daemon itself survives and still accepts a normal authenticated client.
    let (mut desktop, _lines, welcome) = connect_desktop(&dir).await;
    assert!(matches!(welcome, ServerMessage::Welcome { .. }));
    let _ = desktop.shutdown().await;
    let _ = shutdown.send(());
    let _ = server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
