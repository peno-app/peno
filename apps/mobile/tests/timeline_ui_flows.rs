//! Headless checks for the TSX conversation timeline over the Rust bridge.

#[path = "common/tsx_app.rs"]
mod tsx_app;

use sha2::{Digest, Sha256};
use std::time::Duration;
use tsx_app::app_config;

use nsh_engine::{CacheLocation, CacheOptions, ColorScheme};
use nsh_testing::{Headless, MemoryStorage};

fn cache_scope_id(raw: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"peno-offline-v1\0");
    digest.update(raw.as_bytes());
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn credentials() -> serde_json::Value {
    serde_json::json!({
        "url": "ws://127.0.0.1:1/v2/ws",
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

fn seed_cached_conversation(cache_root: &std::path::Path) {
    let scope = cache_scope_id("1:mobile_01:host_01");
    let desktop = cache_root
        .join("app.peno.mobile")
        .join("offline-v1")
        .join("desktops")
        .join(&scope);
    std::fs::create_dir_all(desktop.join("sessions")).unwrap();
    let directory = serde_json::json!({
        "schema": 1,
        "desktop": scope,
        "saved_at_ms": 1,
        "active_workspace": 7,
        "workspace": "Studio",
        "agent": "codex",
        "agents": [{"id": "codex", "name": "Codex"}],
        "workspaces": [{
            "id": 7,
            "name": "Studio",
            "sessions": [{
                "id": 42,
                "title": "Cached session",
                "agent": "codex",
                "status": "idle",
                "writable": true,
                "pinned": true,
                "updated_at_ms": 1234,
                "last_message": "Saved preview"
            }],
            "truncated": false
        }]
    });
    std::fs::write(
        desktop.join("directory.json"),
        serde_json::to_vec(&directory).unwrap(),
    )
    .unwrap();
    let conversation = serde_json::json!({
        "schema": 1,
        "desktop": scope,
        "session": 42,
        "saved_at_ms": 1,
        "has_more": true,
        "truncated": false,
        "messages": [
            {"type": "user", "id": 1, "text": "Project brief"},
            {"type": "thinking", "id": 2, "text": "Considering the approach", "streaming": false, "duration_ms": 1200},
            {"type": "tool", "id": 3, "name": "Read", "summary": "src/main.rs", "status": "done", "output": "fn main() {}"},
            {"type": "assistant", "id": 4, "text": "Cached reply", "streaming": false},
            {"type": "notice", "id": 5, "text": "\u{2063}\u{2063}Sonnet → Opus", "tone": "info"}
        ]
    });
    let key = {
        let mut digest = Sha256::new();
        digest.update(scope.as_bytes());
        digest.update(b"\0");
        digest.update(42u64.to_le_bytes());
        digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    std::fs::write(
        desktop.join("sessions").join(format!("{key}.json")),
        serde_json::to_vec(&conversation).unwrap(),
    )
    .unwrap();
}

#[test]
fn tsx_timeline_renders_rows_disclosures_and_copy_actions() {
    let cache = tempfile::tempdir().unwrap();
    seed_cached_conversation(cache.path());
    let stored = serde_json::json!({
        "serial": 1,
        "active": 1,
        "entries": [{"id": 1, "workspace": "Studio", "credentials": credentials()}]
    })
    .to_string();
    let mut config = app_config();
    config.environment.color_scheme = ColorScheme::Light;
    config.environment.reduce_motion = true;
    config.storage = Some(MemoryStorage::new([("link_v2".to_owned(), stored)]));
    config.cache = CacheOptions::at(CacheLocation::Dir(cache.path().to_path_buf()));
    let mut app = Headless::start(config).unwrap();

    app.wait_for("Cached session").unwrap();
    app.press("Cached session").unwrap();

    app.wait_for("id:chat-timeline").unwrap();
    app.wait_for("id:chat-notices").unwrap();
    app.wait_for("id:chat-offline-messages").unwrap();
    app.wait_for("id:chat-user-bubble").unwrap();
    app.wait_for("Project brief").unwrap();
    app.wait_for("id:chat-assistant-agent").unwrap();
    app.wait_for("id:chat-process").unwrap();
    app.wait_for("id:chat-assistant").unwrap();
    app.wait_for("Cached reply").unwrap();
    app.wait_for("id:chat-copy-reply").unwrap();
    app.wait_for("id:chat-copy-message").unwrap();
    app.wait_for("id:chat-model-switch").unwrap();
    app.wait_for("id:chat-input").unwrap();
    let input = app
        .screen()
        .layout("id:chat-input")
        .unwrap()
        .expect("composer input is laid out")
        .bounds;
    assert!(
        input.size.height.0 >= 52.0,
        "composer input keeps extra vertical padding: {input:?}"
    );
    let composer = app
        .screen()
        .layout("id:chat-composer")
        .unwrap()
        .expect("composer is laid out")
        .bounds;
    let actions = app
        .screen()
        .layout("id:chat-composer-actions")
        .unwrap()
        .expect("composer action row is laid out")
        .bounds;
    let voice = app
        .screen()
        .layout("id:chat-voice-start")
        .unwrap()
        .expect("voice button is laid out")
        .bounds;
    assert_eq!(voice.size.width.0, 48.0);
    assert_eq!(voice.size.height.0, 48.0);
    assert!(
        actions.origin.x.0 - composer.origin.x.0 >= 12.0,
        "composer actions need leading inset: actions={actions:?} composer={composer:?}"
    );
    assert!(
        composer.right().0 - actions.right().0 >= 12.0,
        "composer actions need trailing inset: actions={actions:?} composer={composer:?}"
    );
    assert!(
        composer.bottom().0 - actions.bottom().0 >= 12.0,
        "composer actions need bottom inset: actions={actions:?} composer={composer:?}"
    );
    assert!(
        voice.bottom().0 <= composer.bottom().0 - 12.0,
        "voice button needs bottom inset: voice={voice:?} composer={composer:?}"
    );
    let rest = app
        .screen()
        .view_style("id:chat-composer")
        .unwrap()
        .expect("composer is styled");
    app.type_text("id:chat-input", "").unwrap();
    let focused = app
        .screen()
        .view_style("id:chat-composer")
        .unwrap()
        .expect("composer is styled");
    assert_eq!(
        rest.border_colors, focused.border_colors,
        "focusing the composer should not tint its border"
    );
    assert_eq!(
        rest.background_color, focused.background_color,
        "focusing the composer should not tint its background"
    );

    app.press("id:chat-process").unwrap();
    app.wait_for("id:chat-thinking").unwrap();
    app.wait_for("id:chat-tool").unwrap();
    app.press("id:chat-tool").unwrap();
    app.wait_for("fn main() {}").unwrap();

    app.press("id:chat-copy-reply").unwrap();
    app.wait_for("Copied").unwrap();

    app.back().unwrap();
    app.wait_for("id:chat-sessions").unwrap();
    app.wait_for_gone("id:chat-timeline", Duration::from_secs(2))
        .unwrap();
}
