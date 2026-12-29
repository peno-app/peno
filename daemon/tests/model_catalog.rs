//! Provider model catalog refresh/caching behavior through the daemon API.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use peno_daemon::agent::provider::ProviderKind;
use peno_daemon::state::Store;
use serde_json::json;

mod common;

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct EnvGuard {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl EnvGuard {
    fn set(&mut self, key: &'static str, value: impl AsRef<std::ffi::OsStr>) {
        self.saved.push((key, std::env::var_os(key)));
        unsafe { std::env::set_var(key, value) };
    }
    fn remove(&mut self, key: &'static str) {
        self.saved.push((key, std::env::var_os(key)));
        unsafe { std::env::remove_var(key) };
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..).rev() {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name)
}

fn temp_root(tag: &str) -> common::TestTemp {
    let root = common::temp_dir(&format!("model-catalog-{tag}"));
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::create_dir_all(root.join("project")).unwrap();
    root
}

fn spawn_store(root: &Path, log: &Path) -> EnvGuard {
    let mut env = EnvGuard { saved: Vec::new() };
    env.set("NSH_PENO_NO_STATE", "1");
    env.set("NSH_PENO_HOME", root.join("data"));
    env.set("HOME", root.join("home"));
    // Never execute the real agent CLIs on the developer machine: any of them
    // can spawn updater processes that outlive the test and write to `HOME`.
    for (key, script) in [
        ("NSH_CLAUDE_BIN", "fake-claude.py"),
        ("NSH_PI_BIN", "fake-pi.py"),
        ("NSH_CODEX_BIN", "fake-codex.py"),
        ("NSH_QODER_BIN", "fake-qoder.py"),
        ("NSH_CODEBUDDY_BIN", "fake-codebuddy.py"),
        ("NSH_ANTIGRAVITY_BIN", "fake-antigravity.py"),
        ("NSH_COMMAND_CODE_BIN", "fake-command-code.py"),
        ("NSH_OPENCODE_BIN", "fake-opencode.py"),
        ("NSH_DSH_BIN", "fake-dsh.py"),
        ("NSH_FX_BIN", "fake-fx.py"),
    ] {
        env.set(key, fixture(script));
    }
    env.set("NSH_FAKE_PI_LOG", log);
    env.remove("NSH_FAKE_PI_MODELS");
    env
}

fn probe_count(log: &Path) -> usize {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("\"argv\""))
        .count()
}

/// Model listings are passed through the launch environment instead of the
/// process environment so concurrent daemon threads never observe a torn
/// `setenv` while spawning the fake CLI.
fn set_models(store: Store, models: &str) {
    store.agent_launch_signal().update(|configs| {
        configs.entry(ProviderKind::Pi).or_default().env = format!("NSH_FAKE_PI_MODELS={models}");
    });
}

async fn wait_catalog(
    store: Store,
    kind: ProviderKind,
    predicate: impl Fn(&peno_daemon::state::AgentModelCatalog) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let catalog = store.agent_model_catalog(kind);
        if predicate(&catalog) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for catalog state: {catalog:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn run_local(test: impl std::future::Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, test);
}

#[test]
fn explicit_refresh_forces_a_probe_and_updates_models() {
    let _test = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let root = temp_root("force");
    let log = root.join("pi.log");
    let _env = spawn_store(&root, &log);
    run_local(async {
        let store = Store::new();
        set_models(store, "model-a,model-b");
        let result = peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        );
        assert!(result.is_ok(), "refresh API exists: {result:?}");
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            catalog.loaded
                && !catalog.loading
                && catalog
                    .models
                    .iter()
                    .map(|m| m.id.as_str())
                    .collect::<Vec<_>>()
                    == vec!["model-a", "model-b"]
        })
        .await;
        let probes_after_first = probe_count(&log);
        assert!(probes_after_first >= 1, "force refresh spawned a probe");

        // A fresh catalog is reused without spawning while TTL has not expired.
        peno_daemon::api::dispatch(
            &store,
            "ensure_agent_models_loaded",
            json!({ "provider": "pi" }),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            probe_count(&log),
            probes_after_first,
            "fresh catalog reused"
        );

        // Even though the cache is fresh, an explicit forced refresh probes again.
        set_models(store, "model-c");
        peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            catalog.loaded
                && !catalog.loading
                && catalog
                    .models
                    .iter()
                    .map(|m| m.id.as_str())
                    .collect::<Vec<_>>()
                    == vec!["model-c"]
        })
        .await;
        assert!(probe_count(&log) > probes_after_first, "force bypassed TTL");
    });
    drop(_env);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn empty_probe_keeps_old_models_and_blocks_implicit_retry() {
    let _test = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let root = temp_root("backoff");
    let log = root.join("pi.log");
    let _env = spawn_store(&root, &log);
    run_local(async {
        let store = Store::new();
        set_models(store, "model-a");
        peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            catalog.loaded && !catalog.loading && catalog.models.len() == 1
        })
        .await;
        assert!(probe_count(&log) >= 1);

        set_models(store, "");
        peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            !catalog.loading && catalog.consecutive_failures == 1
        })
        .await;
        let catalog = store.agent_model_catalog(ProviderKind::Pi);
        assert_eq!(
            catalog
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["model-a"],
            "empty probe must keep the previous listing"
        );
        assert!(catalog.last_error.is_some());
        assert!(catalog.next_retry_at.is_some());
        let count_after_failure = probe_count(&log);

        // Implicit ensure during the backoff window does not spawn again.
        peno_daemon::api::dispatch(
            &store,
            "ensure_agent_models_loaded",
            json!({ "provider": "pi" }),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            probe_count(&log),
            count_after_failure,
            "backoff suppresses automatic retry"
        );

        // A forced refresh bypasses backoff and clears failure state on success.
        set_models(store, "model-b");
        peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            !catalog.loading
                && catalog.consecutive_failures == 0
                && catalog.models.iter().any(|m| m.id == "model-b")
        })
        .await;
    });
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn pi_config_change_invalidates_cache_without_force() {
    let _test = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let root = temp_root("config");
    let log = root.join("pi.log");
    let _env = spawn_store(&root, &log);
    run_local(async {
        let store = Store::new();
        set_models(store, "model-a");
        peno_daemon::api::dispatch(
            &store,
            "refresh_agent_models",
            json!({ "provider": "pi", "force": true }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            catalog.loaded && !catalog.loading && catalog.models.len() == 1
        })
        .await;
        let probes_after_first = probe_count(&log);
        assert!(probes_after_first >= 1);

        let models = root.join("home/.pi/agent/models.json");
        std::fs::create_dir_all(models.parent().unwrap()).unwrap();
        std::fs::write(&models, r#"{"providers":{"magpie":{}}}"#).unwrap();

        peno_daemon::api::dispatch(
            &store,
            "ensure_agent_models_loaded",
            json!({ "provider": "pi" }),
        )
        .unwrap();
        wait_catalog(store, ProviderKind::Pi, |catalog| {
            !catalog.loading && probe_count(&log) > probes_after_first
        })
        .await;
        assert!(
            probe_count(&log) > probes_after_first,
            "changed config file re-probed Pi"
        );
    });
    let _ = std::fs::remove_dir_all(root);
}
