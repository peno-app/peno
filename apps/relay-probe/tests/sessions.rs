use relay_probe::{
    DEFAULT_URL, Failure,
    app::{Capabilities, Command, Query, Update, View},
    sessions,
};
use tokio::sync::oneshot;

#[tokio::test]
async fn diagnostic_invitation_cannot_open_sessions() {
    assert!(matches!(
        sessions::phone(DEFAULT_URL, "test1:probe:code", |_, _| panic!()).await,
        Err(Failure::Invitation)
    ));
}

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080"]
async fn declining_confirmation_does_not_open_a_channel() {
    let (issue, ticket) = oneshot::channel();
    let host = sessions::host(DEFAULT_URL, |s| issue.send(s).unwrap(), |_, tx| drop(tx));
    let phone = async {
        let invitation = ticket.await.unwrap();
        sessions::phone(DEFAULT_URL, &invitation, |_, tx| {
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

#[tokio::test]
#[ignore = "requires relayd on 127.0.0.1:8080"]
async fn session_link_requires_both_confirmations_and_exchanges_frames() {
    let (issue, ticket) = oneshot::channel();
    let (host_code, host_confirm) = oneshot::channel();
    let (phone_code, phone_confirm) = oneshot::channel();
    let host = sessions::host(
        DEFAULT_URL,
        |s| issue.send(s).unwrap(),
        |code, tx| host_code.send((code, tx)).unwrap(),
    );
    let phone = async {
        let invitation = ticket.await.unwrap();
        sessions::phone(DEFAULT_URL, &invitation, |code, tx| {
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
    let (mut desktop, mut mobile, _) =
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::try_join!(host, phone, async {
                approve.await;
                Ok(())
            })
        })
        .await
        .unwrap()
        .unwrap();
    let query = Query {
        id: 1,
        command: Command::Send {
            session: 3,
            text: "sample".into(),
        },
    };
    mobile.send(&query).await.unwrap();
    assert_eq!(desktop.recv().await.unwrap(), query);
    let update = Update {
        reply: 1,
        view: View::Sessions {
            workspace: "demo".into(),
            agent: None,
            sessions: vec![],
            truncated: false,
            capabilities: Capabilities {
                stop: true,
                approvals: true,
                allow_always: true,
            },
        },
    };
    desktop.send(&update).await.unwrap();
    assert_eq!(mobile.recv().await.unwrap(), update);
}
