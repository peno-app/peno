//! Headless checks for the TSX Home sessions directory over the Rust bridge.

#[path = "common/tsx_app.rs"]
mod tsx_app;

use sha2::{Digest, Sha256};
use std::time::Duration;
use tsx_app::{app_config, assert_no_js_errors, capture_js_errors};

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

fn seed_directory(cache_root: &std::path::Path) {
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
            "sessions": [
                {
                    "id": 42,
                    "title": "Cached session",
                    "agent": "codex",
                    "status": "idle",
                    "writable": true,
                    "pinned": false,
                    "updated_at_ms": 1234,
                    "last_message": "Saved preview"
                },
                {
                    "id": 43,
                    "title": "Another task",
                    "agent": "codex",
                    "status": "idle",
                    "writable": true,
                    "pinned": false,
                    "updated_at_ms": 1234,
                    "last_message": "Other preview"
                }
            ],
            "truncated": false
        }]
    });
    std::fs::write(
        desktop.join("directory.json"),
        serde_json::to_vec(&directory).unwrap(),
    )
    .unwrap();
}

fn start_app(scheme: ColorScheme) -> (Headless, tempfile::TempDir) {
    let cache = tempfile::tempdir().unwrap();
    seed_directory(cache.path());
    let stored = serde_json::json!({
        "serial": 1,
        "active": 1,
        "entries": [{"id": 1, "workspace": "Studio", "credentials": credentials()}]
    })
    .to_string();
    let mut cfg = app_config();
    cfg.environment.color_scheme = scheme;
    cfg.environment.reduce_motion = true;
    cfg.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    cfg.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(cfg.environment.locale);
    cfg.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    cfg.storage = Some(MemoryStorage::new([("link_v2".to_owned(), stored)]));
    cfg.cache = CacheOptions::at(CacheLocation::Dir(cache.path().to_path_buf()));
    let app = Headless::start(cfg).unwrap();
    (app, cache)
}

#[test]
fn tsx_home_renders_directory_search_and_disclosure() {
    let (mut app, _cache) = start_app(ColorScheme::Light);
    app.wait_for("id:chat-sessions").unwrap();
    app.wait_for("id:chat-offline-banner").unwrap();
    app.wait_for("id:chat-online-status").unwrap();
    app.wait_for("id:sessions-toolbar").unwrap();
    app.wait_for("id:workspace-7").unwrap();
    app.wait_for("id:chat-open-42").unwrap();
    app.wait_for("id:chat-open-43").unwrap();
    app.wait_for("id:chat-last-message").unwrap();
    app.wait_for("id:chat-search-open").unwrap();
    app.wait_for("id:chat-new").unwrap();

    app.press("id:chat-search-open").unwrap();
    app.wait_for("id:chat-search").unwrap();
    app.press("id:chat-search-cancel").unwrap();
    app.wait_for("id:chat-new").unwrap();

    // Folding the workspace hides its session rows.
    app.press("id:workspace-7").unwrap();
    app.wait_for_gone("id:chat-open-42", Duration::from_secs(2))
        .unwrap();
    app.press("id:workspace-7").unwrap();
    app.wait_for("id:chat-open-42").unwrap();

    // Search filters the visible rows and cancels back to the full directory.
    app.press("id:chat-search-open").unwrap();
    app.wait_for("id:chat-search").unwrap();
    app.type_text("id:chat-search", "Another").unwrap();
    app.wait_for("id:chat-open-43").unwrap();
    app.wait_for_gone("id:chat-open-42", Duration::from_secs(2))
        .unwrap();
    app.press("id:chat-search-clear").unwrap();
    app.wait_for("id:chat-open-42").unwrap();
    app.press("id:chat-search-cancel").unwrap();
    app.wait_for("id:chat-new").unwrap();

    // Long press opens the session actions sheet.
    app.long_press("id:chat-open-42").unwrap();
    app.wait_for("id:chat-session-rename").unwrap();
    app.wait_for("id:chat-session-pin").unwrap();
    app.wait_for("id:chat-session-archive").unwrap();
    app.wait_for("id:chat-session-delete").unwrap();
}

#[test]
fn tsx_home_toolbar_title_uses_the_leading_edge_in_both_appearances() {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let (mut app, _cache) = start_app(scheme);
        app.wait_for("id:sessions-toolbar").unwrap();
        let toolbar = app
            .screen()
            .layout("id:sessions-toolbar")
            .unwrap()
            .expect("toolbar is laid out")
            .bounds;
        let heading = app
            .screen()
            .layout("id:sessions-heading")
            .unwrap()
            .or_else(|| app.screen().layout("id:chat-devices").unwrap())
            .expect("toolbar heading is laid out")
            .bounds;
        // The 18 pt leading inset matches the pre-migration Rust toolbar:
        // `items-start` inside the flex-1 area, not a centered title.
        assert!(
            (heading.origin.x.0 - toolbar.origin.x.0 - 18.0).abs() <= 1.0,
            "{scheme:?}: heading x={} toolbar x={}",
            heading.origin.x.0,
            toolbar.origin.x.0
        );
        let new_button = app
            .screen()
            .layout("id:chat-new")
            .unwrap()
            .expect("new session button is laid out")
            .bounds;
        assert_eq!(
            new_button.size.width.0, 48.0,
            "{scheme:?}: new button width"
        );
        assert!(
            new_button.origin.x.0 > heading.origin.x.0,
            "{scheme:?}: actions trail the heading"
        );
    }
}

#[test]
fn tsx_navigation_routes_sync_without_reactive_warnings() {
    let _guard = capture_js_errors();
    let (mut app, _cache) = start_app(ColorScheme::Light);
    app.wait_for("id:chat-sessions").unwrap();

    app.press("Cached session").unwrap();
    app.wait_for("id:chat-timeline").unwrap();
    app.back().unwrap();
    app.wait_for("id:chat-sessions").unwrap();

    app.press("id:chat-online-status").unwrap();
    app.wait_for("id:devices-scroll").unwrap();
    app.back().unwrap();
    app.wait_for("id:chat-sessions").unwrap();

    assert_no_js_errors();
}
