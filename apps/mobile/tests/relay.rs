use std::net::TcpListener;
use std::time::Duration;

use nsh_app_peno_mobile::App;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const SECRET: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";

fn invitation(relay: &str) -> String {
    peno_link::Invite {
        host: "host_01".into(),
        key: KEY.into(),
        pairing: "pair_01".into(),
        code: "cde0123456789abcdef0123456789ab".into(),
        secret: SECRET.into(),
        relay: Some(relay.into()),
        direct: Vec::new(),
    }
    .to_url()
    .unwrap()
}

fn credentials(relay: &str) -> serde_json::Value {
    serde_json::json!({
        "url": relay,
        "device_id": "mobile_01",
        "token": "A".repeat(43),
        "private_key": "A".repeat(43),
        "public_key": "A".repeat(43),
        "pairing_id": "pair_01",
        "peer_id": "host_01",
        "peer_key": "A".repeat(43),
        "secret": "A".repeat(43),
    })
}

fn devices(entries: Vec<serde_json::Value>) -> String {
    serde_json::json!({
        "serial": entries.len(),
        "active": 1,
        "entries": entries,
    })
    .to_string()
}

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
    app.wait_for("Paste an invitation from your desktop first.")
        .unwrap();
    app.set_clipboard(Some("not-an-invitation".to_owned()));
    app.press("id:chat-paste").unwrap();
    app.wait_for(
        "Paste the complete invitation link starting with peno://pair? from your desktop.",
    )
    .unwrap();
    app.type_text("id:chat-invite", "ws://127.0.0.1").unwrap();
    app.press("id:chat-connect").unwrap();
    app.wait_for(
        "Paste the complete invitation link starting with peno://pair? from your desktop.",
    )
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
fn saved_pairing_restores_reconnect_and_forget_clears_it() {
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Reconnecting to your desktop…").unwrap();
    app.wait_for("id:chat-forget").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("APPROVAL NOTIFICATIONS").unwrap();
    app.wait_for("text:/Self-hosted relay/").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Cancel".into()));
    app.press("id:chat-disconnect").unwrap();
    app.wait_for("id:desktop-1").unwrap();
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-invite").unwrap();
    app.back().unwrap();
    app.wait_for_gone("id:add-desktop-sheet", Duration::from_secs(2)).unwrap();
    app.wait_for("id:desktop-1").unwrap();
    app.press("id:desktop-1").unwrap();
    app.wait_for("id:chat-forget").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Unpair".into()));
    app.press("id:chat-forget").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    let saved: serde_json::Value = serde_json::from_str(&storage.entries()["link_v2"]).unwrap();
    assert!(saved["entries"].as_array().unwrap().is_empty());
    assert!(!storage.entries()["link_v2"].contains("mobile_01"));
}

#[test]
fn switching_and_unpairing_keep_other_desktops_and_drafts() {
    let device = |id: u64, workspace: &str| {
        serde_json::json!({
            "id": id,
            "workspace": workspace,
            "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
        })
    };
    let stored = devices(vec![device(1, "Studio"), device(2, "Home")]);
    let storage = nsh_testing::MemoryStorage::new([
        ("link_v2".into(), stored),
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
    let state: serde_json::Value = serde_json::from_str(&storage.entries()["link_v2"]).unwrap();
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
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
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
    let mut app = screen("ws://127.0.0.1:8080/v2/ws");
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
    let link = invitation("ws://127.0.0.1:1/v2/ws");
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut app = Headless::start_with_link(EngineConfig::new(root), &link).unwrap();
    app.wait_for("Disconnected. Check the desktop and relay, then use a new invitation.")
        .unwrap();
}

#[test]
fn invalid_pairing_link_leaves_the_pairing_form_visible() {
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut app =
        Headless::start_with_link(EngineConfig::new(root), "peno://pair?v=2&host=host_01").unwrap();
    app.wait_for("id:chat-invite").unwrap();
}

#[test]
fn direct_only_pairing_shows_lan_route_and_endpoint() {
    let direct_url = "ws://192.168.1.20:6769/v2/link";
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": {
            "url": "",
            "device_id": "mobile_01",
            "token": "",
            "private_key": "A".repeat(43),
            "public_key": "A".repeat(43),
            "pairing_id": "pair_01",
            "peer_id": "host_01",
            "peer_key": "A".repeat(43),
            "secret": "A".repeat(43),
            "direct": [direct_url],
            "last_direct": direct_url,
        },
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("text:/LAN direct only/").unwrap();
    app.wait_for("text:/192.168.1.20:6769/").unwrap();
    app.wait_for(
        "LAN-only pairing has no background notifications. Pair through a relay to enable push.",
    )
    .unwrap();
}

#[test]
fn add_desktop_presents_modal_over_my_desktops_and_keeps_unpair_pinned() {
    use nsh_core::geometry::px;
    use nsh_core::platform::Os;

    let stored = devices(
        (1..=12)
            .map(|id| {
                serde_json::json!({
                    "id": id,
                    "workspace": format!("Desktop {id}"),
                    "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
                })
            })
            .collect(),
    );
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage);
    config.environment.os = Os::Ios;
    config.viewport = nsh_core::geometry::Size::new(px(390.0), px(844.0));
    config.environment.safe_area.top = px(59.0);
    config.environment.safe_area.bottom = px(34.0);
    let mut app = Headless::start(config).unwrap();

    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("id:desktop-add").unwrap();

    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-desktop-sheet").unwrap();
    app.wait_for("id:add-invite").unwrap();
    // Underlying My desktops route stays on the stack.
    assert!(app.screen().layout("id:devices-scroll").unwrap().is_some());

    app.set_clipboard(Some("not an invitation".into()));
    app.press("id:add-paste").unwrap();
    app.wait_for("id:add-error").unwrap();
    app.press("id:add-desktop-cancel").unwrap();
    app.wait_for_gone("id:add-desktop-sheet", Duration::from_secs(2)).unwrap();
    app.wait_for("id:desktop-add").unwrap();

    // Pinned footer stays inside the viewport even after scrolling the long list.
    app.scroll("id:devices-scroll", px(2000.0)).unwrap();
    app.scroll("id:devices-scroll", px(-2000.0)).unwrap();
    let unpair = app.screen().layout("id:chat-disconnect").unwrap().unwrap();
    assert!(!unpair.clipped, "unpair footer must not be clipped: {unpair:?}");
    assert!(unpair.bounds.origin.y + unpair.bounds.size.height <= px(844.0 - 20.0));

    // Relay diagnostics push inside the modal's own stack.
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-invite").unwrap();
    app.press("id:add-test-connection").unwrap();
    app.wait_for("id:run-probe").unwrap();
    app.back().unwrap();
    app.wait_for("id:add-invite").unwrap();
}
