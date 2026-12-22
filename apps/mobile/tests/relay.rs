use std::net::TcpListener;
use std::time::Duration;

use nsh_app_native_agent_mobile::App;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

fn screen(url: &str) -> Headless {
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<App>())).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    app.press("id:show-diagnostics").unwrap();
    app.wait_for("Relay test").unwrap();
    app.clear("id:relay-url").unwrap();
    app.type_text("id:relay-url", url).unwrap();
    app
}

#[test]
fn diagnostics_cannot_grant_access_to_chats() {
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<App>())).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    app.press("id:chat-connect").unwrap();
    app.wait_for("Paste a session invitation from your desktop first.")
        .unwrap();
    app.set_clipboard(Some("test1:not-a-session-invitation".to_owned()));
    app.press("id:chat-paste").unwrap();
    app.wait_for("This is a test invitation. On desktop, cancel the test and choose Create session invitation.").unwrap();
    app.type_text("id:chat-invite", "ws://127.0.0.1").unwrap();
    app.press("id:chat-connect").unwrap();
    app.wait_for("Paste the entire invitation starting with chat1:, not the relay address.")
        .unwrap();
    app.press("id:show-diagnostics").unwrap();
    app.wait_for("id:run-probe").unwrap();
    app.back().unwrap();
    app.wait_for("id:chat-invite").unwrap();
}

#[test]
fn invalid_address_can_be_edited_and_an_in_flight_test_cancelled() {
    let mut app = screen("http://localhost:8080");
    app.press("id:run-probe").unwrap();
    app.wait_for("Test failed").unwrap();
    // Leave the HTTP upgrade pending. No external network or timing-sensitive mock.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    app.clear("id:relay-url").unwrap();
    app.type_text(
        "id:relay-url",
        &format!("ws://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    app.wait_for("Test connection").unwrap();
    app.submit("id:relay-url").unwrap();
    app.wait_for("Cancel").unwrap();
    app.press("id:run-probe").unwrap();
    app.wait_for("Test cancelled").unwrap();
    app.wait_for("Test again").unwrap();
}

#[test]
fn desktop_mode_requires_an_invitation_and_never_falls_back_to_self_test() {
    let mut app = screen("ws://127.0.0.1:8080");
    app.press("id:mode-desktop").unwrap();
    app.wait_for("id:desktop-ticket").unwrap();
    app.type_text("id:desktop-ticket", "not-an-invitation")
        .unwrap();
    app.press("id:run-probe").unwrap();
    app.wait_for("Copy a fresh test invitation from Desktop → Settings → Mobile test.")
        .unwrap();
    app.press("id:mode-local").unwrap();
    app.wait_for_gone("id:desktop-ticket", Duration::from_secs(2))
        .unwrap();
    app.wait_for("Relay test").unwrap();
}

#[test]
fn saved_pairing_restores_reconnect_and_forget_clears_it() {
    let credentials = serde_json::json!({
        "url": "ws://127.0.0.1:1/v1/ws",
        "device_id": "mobile_01",
        "token": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "private_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "public_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "pairing_id": "pair_01",
        "peer_id": "host_01",
        "peer_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "secret": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    });
    let storage =
        nsh_testing::MemoryStorage::new([("session_link_v1".to_owned(), credentials.to_string())]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Reconnecting to your desktop…").unwrap();
    app.wait_for("id:chat-forget").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("Approval notifications").unwrap();
    app.wait_for("text:/Self-hosted relay/").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Cancel".into()));
    app.press("id:chat-disconnect").unwrap();
    app.wait_for("id:desktop-1").unwrap();
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    app.press("id:chat-devices").unwrap();
    app.press("id:desktop-1").unwrap();
    app.wait_for("Reconnecting to your desktop…").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Unpair".into()));
    app.press("id:chat-forget").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!storage.entries().contains_key("session_link_v1"));
    assert!(!storage.entries()["desktops_v2"].contains("mobile_01"));
}

#[test]
fn switching_and_unpairing_keep_other_desktops_and_drafts() {
    let device = |id: u64, workspace: &str| {
        serde_json::json!({
            "id": id, "workspace": workspace,
            "credentials": {
                "url": "ws://127.0.0.1:1/v1/ws", "device_id": format!("phone_{id}"),
                "token": "A".repeat(43), "private_key": "A".repeat(43), "public_key": "A".repeat(43),
                "pairing_id": format!("pair_{id}"), "peer_id": format!("host_{id}"),
                "peer_key": "A".repeat(43), "secret": "A".repeat(43)
            }
        })
    };
    let devices = serde_json::json!({"serial":2, "active":1, "entries":[device(1,"Studio"),device(2,"Home")]});
    let storage = nsh_testing::MemoryStorage::new([
        ("desktops_v2".into(), devices.to_string()),
        (
            "desktop_drafts_v2:1".into(),
            r#"{"7":"studio draft"}"#.into(),
        ),
        ("desktop_drafts_v2:2".into(), r#"{"7":"home draft"}"#.into()),
    ]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("Studio").unwrap();
    app.press("id:desktop-2").unwrap();
    app.wait_for("id:chat-forget").unwrap();
    let state: serde_json::Value = serde_json::from_str(&storage.entries()["desktops_v2"]).unwrap();
    assert_eq!(state["active"], 2);
    assert_eq!(state["entries"].as_array().unwrap().len(), 2);
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Unpair".into()));
    app.press("id:chat-forget").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!storage.entries().contains_key("desktop_drafts_v2:2"));
    assert_eq!(
        storage.entries()["desktop_drafts_v2:1"],
        r#"{"7":"studio draft"}"#
    );
    app.press("id:chat-devices").unwrap();
    app.wait_for("Studio").unwrap();
    assert!(!app.screen().texts().contains(&"Home"));
}

#[test]
fn reconnect_card_shows_reason_attempts_logs_and_retry() {
    let credentials = serde_json::json!({
        "url": "ws://127.0.0.1:1/v1/ws",
        "device_id": "mobile_01",
        "token": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "private_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "public_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "pairing_id": "pair_01",
        "peer_id": "host_01",
        "peer_key": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "secret": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    });
    let storage =
        nsh_testing::MemoryStorage::new([("session_link_v1".to_owned(), credentials.to_string())]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Reconnecting to your desktop…").unwrap();
    app.wait_for("Cannot reach the relay").unwrap();
    let texts = app.screen().texts().join("\n");
    assert!(
        texts
            .lines()
            .any(|line| line.starts_with("Attempt ") && line.contains("retrying in")),
        "expected retry detail on screen: {texts}"
    );
    app.press("id:chat-retry-now").unwrap();
    app.press("id:chat-reconnect-log-toggle").unwrap();
    app.wait_for("text:/Retry requested/").unwrap();
    app.wait_for("text:/Attempt failed · Cannot reach the relay/")
        .unwrap();
    assert!(storage.entries().contains_key("reconnect_diag_v1"));
    app.press("id:chat-reconnect-diagnostics").unwrap();
    app.wait_for("id:run-probe").unwrap();
    app.back().unwrap();
    app.wait_for("Cannot reach the relay").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Unpair".into()));
    app.press("id:chat-forget").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!storage.entries().contains_key("reconnect_diag_v1"));
}

#[test]
#[ignore = "requires a local relayd on 127.0.0.1:8080"]
fn real_relay_round_trip() {
    let mut app = screen("ws://127.0.0.1:8080/v1/ws");
    app.press("id:run-probe").unwrap();
    app.wait_for_within("Round trip passed", Duration::from_secs(17))
        .unwrap();
    assert_eq!(
        app.screen()
            .texts()
            .iter()
            .filter(|s| s.ends_with(" ms"))
            .count(),
        4
    );
    app.clear("id:relay-url").unwrap();
    app.wait_for("Relay test").unwrap();
    assert!(!app.screen().texts().iter().any(|s| s.ends_with(" ms")));
}

#[test]
fn scanned_pairing_link_fills_the_fields_and_connects() {
    let ticket = format!(
        "chat1:host_01:{}:abc.def:{}",
        "A".repeat(43),
        "A".repeat(43)
    );
    let link = relay_probe::pair_link("ws://127.0.0.1:1", &ticket).unwrap();
    let root = nsh_testing::windowed_root::<App>().url_schemes(["nativeagent"]);
    let mut app = Headless::start_with_link(EngineConfig::new(root), &link).unwrap();
    app.wait_for("Disconnected. Check the desktop and relay, then use a new invitation.")
        .unwrap();
}

#[test]
fn scanned_diagnostic_link_opens_the_desktop_test() {
    let key = "TlNILXByb2JlLXYxOgAAAAAAAAAAAAAAAAAAAAAAAAA";
    let ticket = format!("test1:{key}:abc.def");
    let link = relay_probe::pair_link("ws://127.0.0.1:1", &ticket).unwrap();
    let root = nsh_testing::windowed_root::<App>().url_schemes(["nativeagent"]);
    let mut app = Headless::start_with_link(EngineConfig::new(root), &link).unwrap();
    app.wait_for("Connection steps").unwrap();
    app.wait_for("Test failed").unwrap();
}
