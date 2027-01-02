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

#[test]
fn tsx_home_workspace_rows_center_titles_and_round_icons() {
    let (mut app, _cache) = start_app(ColorScheme::Light);
    app.wait_for("id:workspace-7").unwrap();
    let row = app
        .screen()
        .layout("id:workspace-7")
        .unwrap()
        .expect("workspace row is laid out")
        .bounds;
    let title = app
        .screen()
        .layout("id:workspace-7 >> text:Studio")
        .unwrap()
        .expect("workspace title is laid out")
        .bounds;
    let row_center = row.origin.y.0 + row.size.height.0 / 2.0;
    let title_center = title.origin.y.0 + title.size.height.0 / 2.0;
    assert!(
        (row_center - title_center).abs() <= 1.0,
        "workspace title center {title_center} vs row center {row_center}"
    );
    let icon = app
        .screen()
        .view_style("id:workspace-icon-7")
        .unwrap()
        .expect("workspace icon wrapper is styled");
    assert!(
        icon.corner_radii.iter().all(|radius| radius.0 >= 4.0),
        "image workspace icon should be clipped to rounded corners: {:?}",
        icon.corner_radii
    );
}

#[test]
fn tsx_devices_remove_alias_highlight_full_width_and_surface_voice_row() {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let (mut app, _cache) = start_app(scheme);
        app.wait_for("id:chat-online-status").unwrap();
        app.press("id:chat-online-status").unwrap();
        app.wait_for("id:devices-scroll").unwrap();
        app.wait_for("id:desktop-1").unwrap();
        assert!(!app.screen().matches("id:desktop-alias-1").unwrap());
        assert!(!app.shows("别名") && !app.shows("Alias"));

        let scroll = app
            .screen()
            .layout("id:devices-scroll")
            .unwrap()
            .expect("devices scroll is laid out")
            .bounds;
        let rows = app
            .screen()
            .layout("id:desktop-1")
            .unwrap()
            .expect("paired desktop row is laid out")
            .bounds;
        // Content inset is 18 pt on each side; the selected wash spans the full card
        // interior (the card itself has a 1 pt border on each side).
        let expected = scroll.size.width.0 - 38.0;
        assert!(
            (rows.size.width.0 - expected).abs() <= 1.0,
            "{scheme:?}: desktop row width {} vs card interior width {expected}",
            rows.size.width.0
        );

        let card = app
            .screen()
            .layout("id:voice-lang-card")
            .unwrap()
            .expect("speech language card is laid out")
            .bounds;
        let voice = app
            .screen()
            .layout("id:voice-lang-row")
            .unwrap()
            .expect("speech language row is laid out")
            .bounds;
        assert!((card.size.width.0 - voice.size.width.0).abs() <= 2.0);
        let surface = app
            .screen()
            .view_style("id:voice-lang-card")
            .unwrap()
            .expect("speech language card has a style");
        assert!(
            surface.background_color.is_some(),
            "{scheme:?}: speech language row needs the grouped card surface"
        );
    }
}
