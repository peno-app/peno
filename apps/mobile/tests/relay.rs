use std::net::TcpListener;
use std::time::Duration;

use nsh_app_native_agent_mobile::App;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

fn screen(url: &str) -> Headless {
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<App>())).unwrap();
    app.wait_for("Relay test").unwrap();
    app.clear("id:relay-url").unwrap();
    app.type_text("id:relay-url", url).unwrap();
    app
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
