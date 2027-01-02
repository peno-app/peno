//! Headless long-list benchmark for the TSX conversation timeline.
//!
//! Run explicitly with `cargo test --test timeline_perf -- --ignored --nocapture`
//! (debug build, host-dependent wall times) to record mount-batch counts and
//! scroll cost on a 10k-message cached conversation.

#[path = "common/tsx_app.rs"]
mod tsx_app;

use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::Instant;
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

fn seed_10k_conversation(cache_root: &std::path::Path, count: usize) {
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
                "title": "Long conversation",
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
    let messages: Vec<serde_json::Value> = (1..=count)
        .map(|id| {
            if id % 2 == 1 {
                serde_json::json!({"type": "user", "id": id, "text": format!("Message {id}")})
            } else {
                serde_json::json!({"type": "assistant", "id": id, "text": format!("Reply {id}"), "streaming": false})
            }
        })
        .collect();
    let conversation = serde_json::json!({
        "schema": 1,
        "desktop": scope,
        "session": 42,
        "saved_at_ms": 1,
        "has_more": false,
        "truncated": false,
        "messages": messages,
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
#[ignore = "manual long-list benchmark; run with --ignored --nocapture"]
fn tsx_timeline_10k_messages_stays_virtualized() {
    let count = 10_000usize;
    let cache = tempfile::tempdir().unwrap();
    seed_10k_conversation(cache.path(), count);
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
    config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    let batches: Arc<Mutex<Vec<(String, usize)>>> = Arc::new(Mutex::new(Vec::new()));
    let mut app = Headless::start(config).unwrap();
    let observed = batches.clone();
    app.observe(move |step, batch| {
        observed
            .lock()
            .unwrap()
            .push((step.to_owned(), batch.items.len()));
    });

    let start = Instant::now();
    app.wait_for("Long conversation").unwrap();
    app.press("Long conversation").unwrap();
    app.wait_for("id:chat-timeline").unwrap();
    app.wait_for("Reply 10000").unwrap();
    let open = start.elapsed();
    let open_batches = batches.lock().unwrap().clone();
    let open_items: usize = open_batches.iter().map(|(_, n)| *n).sum();
    let open_max: usize = open_batches.iter().map(|(_, n)| *n).max().unwrap_or(0);

    let scroll_start = Instant::now();
    app.scroll("id:chat-timeline", nsh_core::geometry::px(-4000.))
        .unwrap();
    let scroll = scroll_start.elapsed();
    let total_batches = batches.lock().unwrap().clone();
    let scroll_items: usize = total_batches[open_batches.len()..]
        .iter()
        .map(|(_, n)| *n)
        .sum();
    let max_batch: usize = total_batches.iter().map(|(_, n)| *n).max().unwrap_or(0);

    println!(
        "10k-message timeline: open {open:?} ({} batches, {open_items} items, max batch {open_max}), scroll {scroll:?} ({scroll_items} items), max batch overall {max_batch}",
        open_batches.len()
    );
    assert!(
        open_items > 0 && open_items < count * 4,
        "list must be virtualized"
    );
    assert!(max_batch < count * 4, "no full-list remount");
}
