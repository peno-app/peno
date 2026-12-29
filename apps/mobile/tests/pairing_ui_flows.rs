use std::time::Duration;
use sha2::{Digest, Sha256};

use nsh_app_peno_mobile::App;
use nsh_engine::{CacheLocation, CacheOptions, EngineConfig};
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

#[test]
fn pairing_form_has_no_relay_test_entry() {
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<App>())).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!app.shows("仅测试连接"));
    assert!(!app.shows("Test connection only"));
    assert!(!app.screen().matches("id:show-diagnostics").unwrap());
    app.press("id:chat-connect").unwrap();
    app.wait_for("Paste a pairing code from your desktop first.")
        .unwrap();
    app.set_clipboard(Some("not-an-invitation".to_owned()));
    app.press("id:chat-paste").unwrap();
    app.wait_for("Paste the complete pairing code starting with peno://pair? from your desktop.")
        .unwrap();
    app.wait_for("id:chat-clear").unwrap();
    app.press("id:chat-clear").unwrap();
    app.wait_for_gone("id:chat-clear", std::time::Duration::from_secs(2))
        .unwrap();
    assert!(!app.screen().matches("id:chat-error").unwrap());
    assert_eq!(app.screen().input_text("id:chat-invite").unwrap(), Some(""));
    let long_invite = format!("peno://pair?data={}", "x".repeat(400));
    app.set_clipboard(Some(long_invite.clone()));
    app.press("id:chat-paste").unwrap();
    app.wait_for("id:chat-clear").unwrap();
    assert_eq!(
        app.screen().input_text("id:chat-invite").unwrap(),
        Some(long_invite.as_str())
    );
    app.press("id:chat-connect").unwrap();
    app.wait_for("Paste the complete pairing code starting with peno://pair? from your desktop.")
        .unwrap();
}

#[test]
fn saved_pairing_restores_reconnect_and_forget_clears_it() {
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
    config.storage = Some(storage.clone());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Reconnecting to your desktop…").unwrap();
    app.wait_for("id:chat-forget").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("Approval notifications").unwrap();
    app.wait_for("text:/Custom · /").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Cancel".into()));
    app.press("id:chat-disconnect").unwrap();
    app.wait_for("id:desktop-1").unwrap();
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-invite").unwrap();
    app.back().unwrap();
    app.wait_for_gone("id:add-desktop-sheet", Duration::from_secs(2))
        .unwrap();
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
            "alias": workspace,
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
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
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
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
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
    assert!(
        !texts.contains("ws://127.0.0.1:1/v2/ws"),
        "relay URL must stay hidden on reconnect card: {texts}"
    );
    app.press("id:chat-retry-now").unwrap();
    app.press("id:chat-reconnect-log-toggle").unwrap();
    app.wait_for("text:/Retry requested/").unwrap();
    app.wait_for("text:/Attempt failed · Cannot reach the relay/")
        .unwrap();
    assert!(storage.entries().contains_key("reconnect_diag_v1"));
    assert!(
        !app.screen()
            .matches("id:chat-reconnect-diagnostics")
            .unwrap()
    );
    assert!(!app.shows("连接诊断"));
    app.wait_for("Cannot reach the relay").unwrap();
    app.on_dialog(|_| nsh_testing::DialogAnswer::Press("Unpair".into()));
    app.press("id:chat-forget").unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!storage.entries().contains_key("reconnect_diag_v1"));
}

#[test]
fn relay_address_from_invitation_is_not_displayed() {
    let relay = "wss://relay.example.com/v2/ws";
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<App>())).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(app.screen().matches("label:Pairing code").unwrap());
    assert!(!app.shows("Relay address"));
    assert!(app.screen().texts().iter().all(|t| !t.contains(relay)));

    app.set_clipboard(Some(invitation(relay)));
    app.press("id:chat-paste").unwrap();
    app.wait(Duration::from_millis(200)).unwrap();
    assert!(app.screen().texts().iter().all(|t| !t.contains(relay)));

    // Device list shows route type labels, not the relay URL.
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials(relay),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>().url_schemes(["peno"]));
    config.storage = Some(storage);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("text:/Custom · /").unwrap();
    assert!(app.screen().texts().iter().all(|t| !t.contains(relay)));
}

#[test]
fn scanned_pairing_link_fills_the_fields_and_connects() {
    let link = invitation("ws://127.0.0.1:1/v2/ws");
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut app = Headless::start_with_link(EngineConfig::new(root), &link).unwrap();
    app.wait_for("Disconnected. Check the desktop and relay, then use a new pairing code.")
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
fn my_desktops_labels_connection_type_as_official_or_custom() {
    let stored = devices(vec![
        serde_json::json!({
            "id": 1,
            "workspace": "Official",
            "credentials": credentials(peno_link::OFFICIAL_URL),
        }),
        serde_json::json!({
            "id": 2,
            "workspace": "Custom",
            "credentials": credentials("wss://relay.example.com/v2/ws"),
        }),
    ]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>().url_schemes(["peno"]));
    config.storage = Some(storage);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("id:desktop-1 >> text:/^Official · /").unwrap();
    app.wait_for("id:desktop-2 >> text:/^Custom · /").unwrap();
    assert!(!app.shows("Official relay") && !app.shows("Self-hosted relay"));
}

#[test]
fn direct_only_pairing_shows_lan_route_without_endpoint() {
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
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
    config.storage = Some(storage);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("text:/LAN direct · /").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| !t.contains("192.168.1.20"))
    );
    app.wait_for(
        "LAN-only pairing has no background notifications. Pair through a relay to enable push.",
    )
    .unwrap();
}

#[test]
fn add_desktop_presents_modal_over_my_desktops_and_keeps_unpair_pinned() {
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
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
    config.storage = Some(storage);
    config.environment.os = Os::Ios;
    config.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.0), nsh_core::element::px(844.0));
    config.environment.safe_area.top = nsh_core::element::px(59.0);
    config.environment.safe_area.bottom = nsh_core::element::px(34.0);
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
    app.wait_for_gone("id:add-desktop-sheet", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:desktop-add").unwrap();

    // Pinned footer stays inside the viewport even after scrolling the long list.
    app.scroll("id:devices-scroll", nsh_core::element::px(2000.0))
        .unwrap();
    app.scroll("id:devices-scroll", nsh_core::element::px(-2000.0))
        .unwrap();
    let unpair = app.screen().layout("id:chat-disconnect").unwrap().unwrap();
    assert!(
        !unpair.clipped,
        "unpair footer must not be clipped: {unpair:?}"
    );
    assert!(
        unpair.bounds.origin.y + unpair.bounds.size.height <= nsh_core::element::px(844.0 - 20.0)
    );

    // Add sheet has only invitation entry, no relay self-test entry.
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-invite").unwrap();
    assert!(!app.screen().matches("id:add-test-connection").unwrap());
    assert!(!app.shows("仅测试连接"));
}

#[test]
fn in_app_scan_and_url_scheme_share_validated_pairing_flow() {
    use nsh_core::platform::Os;

    use nsh_core::image::ImageData;
    use qrcode::{EcLevel, QrCode};

    fn qr_png(text: &str) -> Vec<u8> {
        let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).unwrap();
        let width = code.width();
        let modules = code.into_colors();
        let quiet = 4;
        let scale = 8u32;
        let px = (width as u32 + quiet * 2) * scale;
        let mut img = image::GrayImage::from_pixel(px, px, image::Luma([255]));
        for y in 0..width {
            for x in 0..width {
                if modules[y * width + x] == qrcode::Color::Dark {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px_x = ((x as u32 + quiet) * scale) + dx;
                            let px_y = ((y as u32 + quiet) * scale) + dy;
                            img.put_pixel(px_x, px_y, image::Luma([0]));
                        }
                    }
                }
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    // Unroutable loopback relay: scans validate + enter Connecting, then fail without crashing.
    let url = invitation("ws://127.0.0.1:9/v2/ws");
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
    config.environment.os = Os::Ios;
    config.environment.reduce_motion = true;
    config.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    app.wait_for("id:chat-scan-qr").unwrap();

    // 1. In-app scanner sheet from Home, cancelled with its Cancel button.
    app.press("id:chat-scan-qr").unwrap();
    app.wait(Duration::from_millis(500)).unwrap();
    assert!(app.shows("Point at the desktop code"));
    app.press("id:scan-cancel").unwrap();
    app.wait_for_gone("id:scan-cancel", Duration::from_secs(3))
        .unwrap();
    app.wait_for("id:chat-invite").unwrap();

    // 2. Scanner accepts only peno://pair links; a random URL stays in the scanner.
    app.press("id:chat-scan-qr").unwrap();
    app.wait(Duration::from_millis(500)).unwrap();
    app.on_pick(|_| {
        vec![nsh_core::picker::PickedFile::new(
            "qr.png",
            "image/png",
            ImageData::new(qr_png("https://example.com/ordinary-qr")),
        )]
    });
    app.press("id:scan-photos").unwrap();
    app.wait_for("Not a valid pairing code").unwrap();
    app.press("id:scan-cancel").unwrap();
    app.wait_for_gone("id:scan-cancel", Duration::from_secs(3))
        .unwrap();

    // 3. Photo pick of a real invitation QR fills the invitation and starts connecting.
    app.press("id:chat-scan-qr").unwrap();
    app.wait(Duration::from_millis(500)).unwrap();
    app.on_pick(move |_| {
        vec![nsh_core::picker::PickedFile::new(
            "qr.png",
            "image/png",
            ImageData::new(qr_png(&url)),
        )]
    });
    app.press("id:scan-photos").unwrap();
    app.wait_for_gone("id:scan-cancel", Duration::from_secs(4))
        .unwrap();
    app.wait(Duration::from_secs(2)).unwrap();
    // Pairing fails on ws://127.0.0.1:9 and returns to Offline with a non-empty error.
    app.wait_for("id:chat-invite").unwrap();

    // 4. Scheme `peno://` opened by the system (camera) while a scan sheet is open dismisses it.
    app.press("id:chat-scan-qr").unwrap();
    app.wait(Duration::from_millis(400)).unwrap();
    let other_url = invitation("ws://127.0.0.1:10/v2/ws");
    app.open_with_url(&other_url).unwrap();
    app.wait_for_gone("id:scan-cancel", Duration::from_secs(4))
        .unwrap();
    app.wait(Duration::from_secs(2)).unwrap();
    app.wait_for("id:chat-invite").unwrap();
}

#[test]
fn scan_from_add_desktop_sheet_and_large_type_layout_stay_usable() {
    use nsh_core::platform::Os;

    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.storage = Some(storage);
    config.environment.os = Os::Ios;
    config.environment.reduce_motion = true;
    config.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-devices").unwrap();
    app.press("id:chat-devices").unwrap();
    app.wait_for("id:desktop-add").unwrap();
    app.press("id:desktop-add").unwrap();
    app.wait_for("id:add-invite").unwrap();
    app.wait_for("id:add-scan-qr").unwrap();

    // Open the scanner from inside Add desktop, cancel it, and return to the intact Add sheet.
    app.press("id:add-scan-qr").unwrap();
    app.wait(Duration::from_millis(500)).unwrap();
    app.press("id:scan-cancel").unwrap();
    app.wait(Duration::from_millis(700)).unwrap();
    assert!(
        !app.shows("Import QR from Photos…"),
        "scanner closed, texts={:?}",
        app.screen().texts()
    );
    app.wait_for("id:add-invite").unwrap();

    // Narrow 320pt viewport with dark Chinese at 1.6x text stays scrollable and unclipped.
    let mut narrow = EngineConfig::new(nsh_testing::windowed_root::<App>());
    narrow.environment.os = Os::Ios;
    narrow.environment.color_scheme = nsh_engine::ColorScheme::Dark;
    narrow.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    narrow.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(narrow.environment.locale);
    narrow.environment.font_scale = 1.6;
    narrow.environment.reduce_motion = true;
    narrow.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(320.), nsh_core::element::px(640.));
    let mut small = Headless::start(narrow).unwrap();
    small.wait_for("id:chat-scan-qr").unwrap();
    small.press("id:chat-scan-qr").unwrap();
    small.wait(Duration::from_millis(500)).unwrap();
    small.wait_for("id:scan-photos").unwrap();
    // The adaptive viewfinder can shrink far enough that no scroll is needed.
    let photos = small.screen().layout("id:scan-photos").unwrap().unwrap();
    if photos.clipped || photos.bounds.bottom().0 > 640. {
        small
            .scroll("id:scan-scroll", nsh_core::element::px(600.))
            .unwrap();
    }
    let photos = small.screen().layout("id:scan-photos").unwrap().unwrap();
    assert!(
        !photos.clipped && photos.bounds.bottom().0 <= 640.,
        "{photos:?}"
    );
    // Every fixed action remains reachable by id and enabled.
    assert!(small.screen().enabled("id:scan-cancel").unwrap());
    assert!(small.screen().enabled("id:scan-photos").unwrap());
    small.press("id:scan-cancel").unwrap();
    small.wait(Duration::from_millis(700)).unwrap();
    assert!(!small.shows("从相册选择二维码…"));
}

#[test]
fn pairing_form_shows_validity_hint_and_keeps_connect_reachable() {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-invite").unwrap();
    assert!(!app.screen().matches("id:chat-invite-valid").unwrap());
    assert!(app.screen().enabled("id:chat-connect").unwrap());

    app.press("id:chat-connect").unwrap();
    app.wait_for("请先粘贴桌面端的配对码。").unwrap();

    let invite = invitation("wss://relay.example/v2/ws");
    app.set_clipboard(Some(invite.clone()));
    app.press("id:chat-paste").unwrap();
    app.wait_for("id:chat-invite-valid").unwrap();
    assert!(!app.screen().matches("id:chat-error").unwrap());
    assert_eq!(
        app.screen().input_text("id:chat-invite").unwrap(),
        Some(invite.as_str())
    );
    // Paste and Clear occupy the same slot; editing a recognized link removes its hint.
    assert!(!app.screen().matches("id:chat-paste").unwrap());
    app.press("id:chat-clear").unwrap();
    assert!(!app.screen().matches("id:chat-invite-valid").unwrap());
    app.set_clipboard(Some("peno://pair?bad=1".to_owned()));
    app.press("id:chat-paste").unwrap();
    app.wait_for_gone("id:chat-invite-valid", Duration::from_secs(2))
        .unwrap();
}

#[test]
fn offline_pairing_prioritizes_scan_and_reveals_guide_on_demand() {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
    config.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-scan-qr").unwrap();

    let scan = app.screen().layout("id:chat-scan-qr").unwrap().unwrap();
    let invite = app.screen().layout("id:chat-invite").unwrap().unwrap();
    let connect = app.screen().layout("id:chat-connect").unwrap().unwrap();
    assert_eq!(scan.bounds.size.height, nsh_core::element::px(54.));
    assert_eq!(scan.bounds.origin.x, nsh_core::element::px(22.));
    assert_eq!(scan.bounds.size.width, nsh_core::element::px(346.));
    assert!(scan.bounds.origin.y < invite.bounds.origin.y);
    assert!(invite.bounds.origin.y < connect.bounds.origin.y);
    assert_eq!(connect.bounds.size.height, nsh_core::element::px(52.));
    assert!(!app.shows("连接你的电脑"));
    assert!(!app.shows("在电脑上选择「生成配对码」。"));

    app.press("id:chat-guide-toggle").unwrap();
    app.wait_for("在电脑上选择「生成配对码」。").unwrap();
    assert_eq!(
        app.screen()
            .accessibility_state("id:chat-guide-toggle")
            .unwrap()
            .expanded,
        Some(true)
    );
    app.press("id:chat-guide-toggle").unwrap();
    app.wait_for_gone("在电脑上选择「生成配对码」。", Duration::from_secs(2))
        .unwrap();

    // Saved desktops appear below the form when devices exist.
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "workspace": "Studio",
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let mut cfg2 = EngineConfig::new(nsh_testing::windowed_root::<App>());
    cfg2.storage = Some(storage);
    cfg2.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    cfg2.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(cfg2.environment.locale);
    cfg2.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    let mut app2 = Headless::start(cfg2).unwrap();
    app2.wait_for("id:chat-devices").unwrap();
    assert_eq!(
        app2.screen()
            .layout("id:chat-devices")
            .unwrap()
            .unwrap()
            .bounds
            .size
            .height,
        nsh_core::element::px(56.)
    );
}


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

fn cache_session_key(scope: &str, session: u64) -> String {
    let mut digest = Sha256::new();
    digest.update(scope.as_bytes());
    digest.update(b"\0");
    digest.update(session.to_le_bytes());
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn seed_offline_cache(cache_root: &std::path::Path) {
    let scope = cache_scope_id("1:mobile_01:host_01");
    let desktop = cache_root
        .join("default")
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
                "pinned": false,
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
            {"type": "user", "id": 1, "text": "Cached hello"},
            {"type": "assistant", "id": 2, "text": "Cached reply", "streaming": false}
        ]
    });
    std::fs::write(
        desktop
            .join("sessions")
            .join(format!("{}.json", cache_session_key(&scope, 42))),
        serde_json::to_vec(&conversation).unwrap(),
    )
    .unwrap();
}

#[test]
fn cold_start_restores_cached_directory_and_messages_offline() {
    let cache = tempfile::tempdir().unwrap();
    seed_offline_cache(cache.path());
    let stored = devices(vec![serde_json::json!({
        "id": 1,
        "credentials": credentials("ws://127.0.0.1:1/v2/ws"),
    })]);
    let storage = nsh_testing::MemoryStorage::new([("link_v2".to_owned(), stored)]);
    let root = nsh_testing::windowed_root::<App>().url_schemes(["peno"]);
    let mut config = EngineConfig::new(root);
    config.storage = Some(storage);
    config.cache = CacheOptions::at(CacheLocation::Dir(cache.path().to_path_buf()));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Cached session").unwrap();
    app.wait_for("id:chat-offline-banner").unwrap();
    assert!(!app.shows("Reconnecting to your desktop…"));

    app.press("Cached session").unwrap();
    app.wait_for("Cached hello").unwrap();
    app.wait_for("Cached reply").unwrap();
    app.wait_for("id:chat-offline-messages").unwrap();
    app.wait_for("id:chat-input").unwrap();
}
