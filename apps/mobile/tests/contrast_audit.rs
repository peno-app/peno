//! WCAG contrast audit across all mobile screens and state branches.
//! Walks every rendered view node via `view:<NodeId>` selectors, resolves each
//! text node's foreground and its composited ancestor backgrounds, and flags
//! any text below 4.5:1 contrast in both Light and Dark appearances.

#[path = "common/tsx_app.rs"]
mod tsx_app;

use nsh_engine::ColorScheme;
use nsh_testing::{Headless, MemoryStorage};
use sha2::{Digest, Sha256};
use tsx_app::app_config;

fn luma(channel: u32) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn blend(fg: u32, bg: u32, alpha: f64) -> u32 {
    let mix = |f: u32, b: u32| {
        (f as f64 * alpha + b as f64 * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (mix((fg >> 24) & 0xff, (bg >> 24) & 0xff) << 24)
        | (mix((fg >> 16) & 0xff, (bg >> 16) & 0xff) << 16)
        | (mix((fg >> 8) & 0xff, (bg >> 8) & 0xff) << 8)
        | 0xff
}

fn contrast(fg: u32, bg: u32) -> f64 {
    let l1 = 0.2126 * luma((fg >> 24) & 0xff)
        + 0.7152 * luma((fg >> 16) & 0xff)
        + 0.0722 * luma((fg >> 8) & 0xff);
    let l2 = 0.2126 * luma((bg >> 24) & 0xff)
        + 0.7152 * luma((bg >> 16) & 0xff)
        + 0.0722 * luma((bg >> 8) & 0xff);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn audit_screen(app: &Headless, scheme: ColorScheme, page_label: &str) {
    let screen = app.screen();
    let nodes = screen.layout_nodes();
    let base_bg: u32 = if matches!(scheme, ColorScheme::Dark) {
        0x232220ff
    } else {
        0xfffefcff
    };

    let mut problems = Vec::new();
    let texts: Vec<String> = {
        let mut v: Vec<String> = screen
            .texts()
            .into_iter()
            .map(str::trim)
            .filter(|t| t.chars().count() >= 2 && !t.contains('\u{fffc}'))
            .map(str::to_owned)
            .collect();
        v.sort();
        v.dedup();
        v
    };
    for text in &texts {
        let sel = format!("text:{text}");
        if screen.count(&sel).unwrap_or(0) != 1 {
            continue;
        }
        let Ok(Some(layout)) = screen.layout(&sel) else {
            continue;
        };
        if layout.hidden || layout.clipped || layout.bounds.size.width.0 <= 0.0 {
            continue;
        }
        let Ok(style) = screen.span_style(&sel) else {
            continue;
        };
        let fg = style.color.0;
        // Walk the owning text view's ancestor chain (root → leaf) for backgrounds.
        // Geometric hit-testing against all nodes can pick sibling/overlay views
        // (such as a modal's button over the underlying screen's label).
        let text_view = nodes
            .iter()
            .filter(|n| {
                !n.hidden
                    && n.text.is_some()
                    && layout.bounds.origin.x.0 >= n.bounds.origin.x.0 - 1.0
                    && layout.bounds.origin.y.0 >= n.bounds.origin.y.0 - 1.0
                    && layout.bounds.origin.x.0 + layout.bounds.size.width.0
                        <= n.bounds.origin.x.0 + n.bounds.size.width.0 + 1.0
                    && layout.bounds.origin.y.0 + layout.bounds.size.height.0
                        <= n.bounds.origin.y.0 + n.bounds.size.height.0 + 1.0
            })
            .min_by(|a, b| {
                (a.bounds.size.width.0 * a.bounds.size.height.0)
                    .partial_cmp(&(b.bounds.size.width.0 * b.bounds.size.height.0))
                    .unwrap()
            });
        let mut by_id = std::collections::HashMap::new();
        for n in &nodes {
            by_id.insert(n.id, n);
        }
        let mut candidates = Vec::new();
        let mut cursor = text_view.map(|n| n.id);
        while let Some(id) = cursor {
            if let Some(node) = by_id.get(&id) {
                if !node.hidden {
                    candidates.push(*node);
                }
                cursor = Some(node.parent);
            } else {
                break;
            }
        }
        let mut bg = base_bg;
        for cand in candidates {
            if let Ok(Some(vs)) = screen.view_style(&format!("view:{}", cand.id))
                && let Some(c) = vs.background_color
            {
                let a = ((c & 0xff) as f64 / 255.0) * vs.effective_opacity.min(1.0) as f64;
                if a >= 0.5 {
                    bg = blend(c, bg, a);
                }
                if a >= 0.9 {
                    break;
                }
            }
        }
        let ratio = contrast(fg, bg);
        if ratio < 4.5 {
            problems.push(format!(
                "`{text}` fg=#{fg:08x} bg=#{bg:08x} size={:.1} ratio={ratio:.2}",
                style.font_size.0
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "[{page_label}] {count} low-contrast text node(s) (<4.5):\n{details}",
        count = problems.len(),
        details = problems.join("\n")
    );
}

fn start_app(scheme: ColorScheme, storage_json: Option<&str>) -> Headless {
    let mut cfg = app_config();
    cfg.environment.color_scheme = scheme;
    cfg.environment.reduce_motion = true;
    cfg.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    cfg.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(cfg.environment.locale);
    cfg.viewport =
        nsh_core::geometry::Size::new(nsh_core::element::px(390.), nsh_core::element::px(844.));
    if let Some(json) = storage_json {
        cfg.storage = Some(MemoryStorage::new([(
            "link_v2".to_owned(),
            json.to_owned(),
        )]));
    }
    Headless::start(cfg).unwrap()
}

fn cred(url: &str, peer: &str) -> serde_json::Value {
    serde_json::json!({
        "url": url, "device_id": format!("dev-{peer}"), "token": "A".repeat(43),
        "private_key": "A".repeat(43), "public_key": "A".repeat(43),
        "pairing_id": format!("pair-{peer}"), "peer_id": peer, "peer_key": "A".repeat(43),
        "secret": "A".repeat(43),
    })
}

fn invitation_ticket() -> String {
    peno_link::Invite {
        host: "host_01".into(),
        key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
        pairing: "pair_01".into(),
        code: "cde0123456789abcdef0123456789ab".into(),
        secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
        relay: Some("wss://relay.example/v2/ws".into()),
        direct: Vec::new(),
    }
    .to_url()
    .unwrap()
}

#[test]
fn offline_and_pairing_branches_have_45_contrast_in_light_and_dark() {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut app = start_app(scheme, None);
        app.wait_for("id:chat-connect").unwrap();
        audit_screen(&app, scheme, &format!("Offline initial {scheme:?}"));

        app.set_clipboard(Some("bad-url".into()));
        app.press("id:chat-paste").unwrap();
        app.wait_for("id:chat-error").unwrap();
        audit_screen(&app, scheme, &format!("Offline error {scheme:?}"));

        assert!(!app.screen().matches("id:chat-paste").unwrap());
        app.press("id:chat-clear").unwrap();
        app.set_clipboard(Some(invitation_ticket()));
        app.press("id:chat-paste").unwrap();
        app.wait_for("id:chat-invite-valid").unwrap();
        audit_screen(&app, scheme, &format!("Offline valid invite {scheme:?}"));

        let stored = serde_json::json!({
            "serial": 1, "active": 1,
            "entries": [{"id": 1, "workspace": "Studio", "credentials": cred("ws://127.0.0.1:1/v2/ws", "p1")}]
        })
        .to_string();
        let mut app2 = start_app(scheme, Some(&stored));
        app2.wait_for("正在重新连接桌面端…")
            .or_else(|_| app2.wait_for("Reconnecting to your desktop…"))
            .unwrap();
        app2.wait_for("id:chat-forget").unwrap();
        audit_screen(&app2, scheme, &format!("Reconnecting {scheme:?}"));

        app2.press("id:chat-devices").unwrap();
        app2.wait_for("id:desktop-1").unwrap();
        audit_screen(&app2, scheme, &format!("My desktops {scheme:?}"));

        app2.press("id:desktop-add").unwrap();
        app2.wait_for("id:add-invite").unwrap();
        audit_screen(&app2, scheme, &format!("Add desktop sheet {scheme:?}"));

        // Scan modal contrast is verified in unit test scan::tests::scan_sheet_labels_meet_45_contrast.
    }
}

fn cache_scope_id(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update(b"peno-offline-v1\0");
    digest.update(raw.as_bytes());
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn cached_home_directory_has_45_contrast_in_light_and_dark() {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let cache = tempfile::tempdir().unwrap();
        let scope = cache_scope_id("1:mobile_01:host_01");
        let desktop = cache
            .path()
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
            "has_more": false,
            "truncated": false,
            "messages": [
                {"type": "user", "id": 1, "text": "Cached hello"},
                {"type": "thinking", "id": 2, "text": "Considering the approach", "streaming": false, "duration_ms": 1200},
                {"type": "tool", "id": 3, "name": "Read", "summary": "src/main.rs", "status": "done", "output": "fn main() {}"},
                {"type": "assistant", "id": 4, "text": "Cached reply", "streaming": false},
                {"type": "notice", "id": 5, "text": "Session notice", "tone": "warning"}
            ]
        });
        let mut key = Sha256::new();
        key.update(scope.as_bytes());
        key.update(b"\0");
        key.update(42u64.to_le_bytes());
        let key = key
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        std::fs::write(
            desktop.join("sessions").join(format!("{key}.json")),
            serde_json::to_vec(&conversation).unwrap(),
        )
        .unwrap();
        let stored = serde_json::json!({
            "serial": 1,
            "active": 1,
            "entries": [{
                "id": 1,
                "workspace": "Studio",
                "credentials": {
                    "url": "ws://127.0.0.1:1/v2/ws",
                    "device_id": "mobile_01",
                    "token": "A".repeat(43),
                    "private_key": "A".repeat(43),
                    "public_key": "A".repeat(43),
                    "pairing_id": "pair_01",
                    "peer_id": "host_01",
                    "peer_key": "A".repeat(43),
                    "secret": "A".repeat(43)
                }
            }]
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
        cfg.cache = nsh_engine::CacheOptions::at(nsh_engine::CacheLocation::Dir(
            cache.path().to_path_buf(),
        ));
        let mut app = Headless::start(cfg).unwrap();
        app.wait_for("Cached session").unwrap();
        audit_screen(&app, scheme, &format!("Cached Home {scheme:?}"));
        app.press("Cached session").unwrap();
        app.wait_for("id:chat-timeline").unwrap();
        app.wait_for("Cached hello").unwrap();
        app.press("id:chat-process").unwrap();
        app.wait_for("id:chat-tool").unwrap();
        audit_screen(&app, scheme, &format!("Cached Timeline {scheme:?}"));
    }
}
