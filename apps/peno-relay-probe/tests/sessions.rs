use peno_relay_probe::{
    Failure, LOCAL_URL,
    app::{Capabilities, Command, Query, Update, View},
    sessions::{self, Credentials, Host, Phone},
};
use tokio::sync::oneshot;

#[test]
fn credentials_round_trip_as_json() {
    let credentials = Credentials {
        url: "wss://relay.example.com/v1/ws".into(),
        device_id: "host_01".into(),
        token: "token".into(),
        private_key: "private".into(),
        public_key: "public".into(),
        pairing_id: "pair_01".into(),
        peer_id: "mobile_01".into(),
        peer_key: "peer".into(),
        secret: "secret".into(),
    };
    let json = serde_json::to_string(&credentials).unwrap();
    assert_eq!(
        serde_json::from_str::<Credentials>(&json).unwrap(),
        credentials
    );
}

#[tokio::test]
async fn diagnostic_invitation_cannot_open_sessions() {
    assert!(matches!(
        sessions::phone_pair(LOCAL_URL, "test1:probe:code", |_, _| panic!()).await,
        Err(Failure::Invitation)
    ));
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080"]
async fn declining_confirmation_does_not_open_a_channel() {
    let (issue, ticket) = oneshot::channel();
    let host = sessions::host_pair(LOCAL_URL, |s| issue.send(s).unwrap(), |_, tx| drop(tx));
    let phone = async {
        let invitation = ticket.await.unwrap();
        sessions::phone_pair(LOCAL_URL, &invitation, |_, tx| {
            let _ = tx.send(());
        })
        .await
    };
    let (desktop, mobile) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        tokio::join!(host, phone)
    })
    .await
    .unwrap();
    assert!(matches!(desktop, Err(Failure::Cancelled)));
    assert!(mobile.is_err());
}

async fn pair_once() -> (Host, Credentials, Phone, Credentials) {
    let (issue, ticket) = oneshot::channel();
    let (host_code, host_confirm) = oneshot::channel();
    let (phone_code, phone_confirm) = oneshot::channel();
    let host = sessions::host_pair(
        LOCAL_URL,
        |s| issue.send(s).unwrap(),
        |code, tx| host_code.send((code, tx)).unwrap(),
    );
    let phone = async {
        let invitation = ticket.await.unwrap();
        sessions::phone_pair(LOCAL_URL, &invitation, |code, tx| {
            phone_code.send((code, tx)).unwrap()
        })
        .await
    };
    let approve = async {
        let (a, host) = host_confirm.await.unwrap();
        let (b, phone) = phone_confirm.await.unwrap();
        assert_eq!(a, b);
        phone.send(()).unwrap();
        host.send(()).unwrap();
    };
    let ((desktop, host_credentials), (mobile, phone_credentials), _) =
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::try_join!(host, phone, async {
                approve.await;
                Ok::<(), Failure>(())
            })
        })
        .await
        .unwrap()
        .unwrap();
    (desktop, host_credentials, mobile, phone_credentials)
}

fn sample_query() -> Query {
    Query {
        id: 1,
        command: Command::Send {
            session: 3,
            text: "sample".into(),
            picked_skill: None,
        },
    }
}

fn sample_update() -> Update {
    Update {
        reply: 1,
        view: View::Sessions {
            workspace: "demo".into(),
            workspace_count: 1,
            agent: None,
            agents: vec![],
            agent_icons: Default::default(),
            sessions: vec![],
            truncated: false,
            capabilities: Capabilities {
                stop: true,
                approvals: true,
                allow_always: true,
                queue: true,
                controls: true,
                manage: true,
                attachments: true,
                skills: true,
                quotas: false,
            },
        },
    }
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080"]
async fn session_link_requires_both_confirmations_and_exchanges_frames() {
    let (mut desktop, _, mut mobile, _) = pair_once().await;
    let query = sample_query();
    mobile.send(&query).await.unwrap();
    assert_eq!(
        desktop.recv().await.unwrap(),
        peno_relay_probe::app::HostFrame::Query(query)
    );
    let update = sample_update();
    desktop.send(&update).await.unwrap();
    assert_eq!(mobile.recv().await.unwrap(), update);
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080"]
async fn persisted_credentials_resume_without_an_invitation() {
    let (mut desktop, host_credentials, mut mobile, phone_credentials) = pair_once().await;
    mobile.send(&sample_query()).await.unwrap();
    desktop.recv().await.unwrap();
    drop(desktop);
    drop(mobile);
    let (mut desktop, mut mobile) =
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::try_join!(
                sessions::host_resume(&host_credentials),
                sessions::phone_resume(&phone_credentials)
            )
        })
        .await
        .unwrap()
        .unwrap();
    let query = sample_query();
    mobile.send(&query).await.unwrap();
    assert_eq!(
        desktop.recv().await.unwrap(),
        peno_relay_probe::app::HostFrame::Query(query)
    );
    let update = sample_update();
    desktop.send(&update).await.unwrap();
    assert_eq!(mobile.recv().await.unwrap(), update);
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080 without APNs credentials"]
async fn push_registration_error_does_not_break_the_session_link() {
    let (mut desktop, _, mut mobile, _) = pair_once().await;
    assert!(!mobile.push_supported());
    let token = "ab".repeat(32);
    assert!(matches!(
        mobile.register_push(&token).await,
        Err(Failure::Rejected)
    ));
    let query = sample_query();
    mobile.send(&query).await.unwrap();
    assert_eq!(
        desktop.recv().await.unwrap(),
        peno_relay_probe::app::HostFrame::Query(query)
    );
    let update = sample_update();
    desktop.send(&update).await.unwrap();
    assert_eq!(mobile.recv().await.unwrap(), update);
}

#[tokio::test]
async fn phone_resume_reports_peer_offline_when_desktop_never_splices() {
    use base64::Engine as _;
    use futures_util::{SinkExt, StreamExt};
    use peno_protocol::envelope::{Hello, RelayRequest, RelayResponse, Request, Response, Role};
    use tokio::net::TcpListener;
    use tokio_tungstenite::{accept_async, tungstenite::Message};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        let Message::Text(text) = ws.next().await.unwrap().unwrap() else {
            panic!("expected hello text frame");
        };
        let request: RelayRequest = serde_json::from_str(text.as_str()).unwrap();
        assert!(matches!(
            request.frame,
            Request::Hello(Hello::Reconnect { .. })
        ));
        let welcome = RelayResponse::new(Response::Welcome {
            device_id: "mobile_01".into(),
            role: Role::Mobile,
            push: false,
            token: None,
        });
        ws.send(Message::Text(
            serde_json::to_string(&welcome).unwrap().into(),
        ))
        .await
        .unwrap();
        let Message::Text(text) = ws.next().await.unwrap().unwrap() else {
            panic!("expected splice text frame");
        };
        let request: RelayRequest = serde_json::from_str(text.as_str()).unwrap();
        let Request::Splice { pairing_id } = request.frame else {
            panic!("expected splice request");
        };
        let status = RelayResponse::new(Response::SpliceStatus {
            pairing_id,
            online: false,
        });
        ws.send(Message::Text(
            serde_json::to_string(&status).unwrap().into(),
        ))
        .await
        .unwrap();
        let _ = ws.next().await;
    });
    let encode = |byte: u8| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([byte; 32]);
    let credentials = Credentials {
        url: format!("ws://{address}/v1/ws"),
        device_id: "mobile_01".into(),
        token: "token".into(),
        private_key: encode(1),
        public_key: encode(2),
        pairing_id: "pair_01".into(),
        peer_id: "host_01".into(),
        peer_key: encode(3),
        secret: encode(4),
    };
    let error = match sessions::phone_resume(&credentials).await {
        Ok(_) => panic!("resume unexpectedly connected"),
        Err(error) => error,
    };
    assert_eq!(error, Failure::PeerOffline);
    server.abort();
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080 without APNs credentials"]
async fn host_push_reports_unavailable_without_apns() {
    let (_desktop, host_credentials, _mobile, _) = pair_once().await;
    assert!(matches!(
        sessions::host_push(&host_credentials).await,
        Err(Failure::Rejected)
    ));
}
