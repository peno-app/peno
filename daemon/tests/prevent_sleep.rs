//! Keep-awake helper lifecycle tests for the daemon engine.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use peno_daemon::api::engine::EngineHandle;
use serde_json::json;

static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct HelperEnv {
    _guard: tokio::sync::MutexGuard<'static, ()>,
}

impl Drop for HelperEnv {
    fn drop(&mut self) {
        // SAFETY: tests holding ENV are serialized.
        unsafe {
            std::env::remove_var("NSH_KEEP_AWAKE_BIN");
            std::env::remove_var("NSH_FAKE_KEEP_AWAKE_LOG");
            std::env::remove_var("NSH_PENO_HOME");
        }
    }
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/fake-keep-awake.py")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nsh-daemon-keep-awake-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn configure_helper(log: &Path) -> HelperEnv {
    let guard = ENV.lock().await;
    // SAFETY: tests holding ENV are serialized.
    unsafe {
        std::env::set_var("NSH_KEEP_AWAKE_BIN", fixture());
        std::env::set_var("NSH_FAKE_KEEP_AWAKE_LOG", log);
        std::env::set_var("NSH_PENO_HOME", log.parent().expect("helper log directory"));
    }
    HelperEnv { _guard: guard }
}

fn helper_starts(log: &Path) -> Vec<(u32, String)> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("start pid=")?;
            let (pid, args) = rest.split_once(" args=")?;
            Some((pid.parse().ok()?, args.to_owned()))
        })
        .collect()
}

fn process_alive(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

async fn wait_for_helpers(log: &Path, count: usize) -> Vec<(u32, String)> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let starts = helper_starts(log);
        if starts.len() >= count {
            return starts;
        }
        assert!(
            Instant::now() < deadline,
            "keep-awake helper did not start: {starts:?}"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

async fn wait_for_exit(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "keep-awake helper {pid} is still running"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

fn assert_helper_args(args: &str) {
    #[cfg(target_os = "macos")]
    {
        let tokens: Vec<&str> = args.split_whitespace().collect();
        assert!(tokens.contains(&"-i"), "{args}");
        assert!(tokens.contains(&"-w"), "{args}");
        let pid = std::process::id().to_string();
        assert!(
            tokens.contains(&pid.as_str()),
            "waits for daemon pid {pid}: {args}"
        );
    }
    #[cfg(target_os = "linux")]
    {
        assert!(args.contains("--what=idle"), "{args}");
        assert!(args.contains("--mode=block"), "{args}");
        assert!(args.split_whitespace().any(|arg| arg == "cat"), "{args}");
    }
}

fn prevent_sleep_value(
    snapshot: &peno_daemon::state::snapshot::StateSnapshot,
) -> serde_json::Value {
    serde_json::to_value(snapshot).unwrap()["prevent_sleep"].clone()
}

#[tokio::test]
async fn prevent_sleep_toggles_helper_and_persists() {
    let dir = temp_dir("toggle");
    let log = dir.join("keep-awake.log");
    let _env = configure_helper(&log).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    let initial = engine.latest().await.expect("initial snapshot");
    assert_eq!(prevent_sleep_value(&initial), json!(false));
    assert!(helper_starts(&log).is_empty(), "off by default");

    let reply = engine
        .call("set_prevent_sleep".into(), json!({ "enabled": true }))
        .await
        .expect("reply");
    reply.result.expect("enable prevent_sleep");
    assert_eq!(prevent_sleep_value(&reply.snapshot), json!(true));
    engine.flush_save().await;
    let state = std::fs::read_to_string(dir.join("state.json")).expect("state.json saved");
    let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(parsed["prevent_sleep"], json!(true), "{state}");

    let starts = wait_for_helpers(&log, 1).await;
    let (first_pid, first_args) = starts[0].clone();
    assert_helper_args(&first_args);
    assert!(process_alive(first_pid), "helper {first_pid} is running");

    let reply = engine
        .call("set_prevent_sleep".into(), json!({ "enabled": false }))
        .await
        .expect("reply");
    reply.result.expect("disable prevent_sleep");
    assert_eq!(prevent_sleep_value(&reply.snapshot), json!(false));
    wait_for_exit(first_pid).await;
    engine.flush_save().await;
    let state = std::fs::read_to_string(dir.join("state.json")).expect("state.json saved");
    let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(parsed["prevent_sleep"], json!(false), "{state}");

    let reply = engine
        .call("set_prevent_sleep".into(), json!({ "enabled": true }))
        .await
        .expect("reply");
    reply.result.expect("enable prevent_sleep again");
    let starts = wait_for_helpers(&log, 2).await;
    let (second_pid, _) = starts[1].clone();
    assert!(process_alive(second_pid), "helper {second_pid} is running");
    drop(engine);
    wait_for_exit(second_pid).await;

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn prevent_sleep_restores_helper_after_daemon_restart() {
    let dir = temp_dir("restart");
    let log = dir.join("keep-awake.log");
    let _env = configure_helper(&log).await;

    {
        let engine = EngineHandle::spawn(dir.clone()).unwrap();
        engine
            .call("set_prevent_sleep".into(), json!({ "enabled": true }))
            .await
            .expect("reply")
            .result
            .expect("enable prevent_sleep");
        let starts = wait_for_helpers(&log, 1).await;
        let pid = starts[0].0;
        assert!(process_alive(pid), "helper {pid} is running");
        drop(engine);
        wait_for_exit(pid).await;
    }

    let engine = EngineHandle::spawn(dir.clone()).unwrap();
    let snapshot = engine.latest().await.expect("restarted snapshot");
    assert_eq!(prevent_sleep_value(&snapshot), json!(true));
    let starts = wait_for_helpers(&log, 2).await;
    let (restored_pid, restored_args) = starts[1].clone();
    assert_helper_args(&restored_args);
    assert!(
        process_alive(restored_pid),
        "restored setting starts helper {restored_pid}"
    );
    engine
        .call("set_prevent_sleep".into(), json!({ "enabled": false }))
        .await
        .expect("reply")
        .result
        .expect("disable prevent_sleep");
    wait_for_exit(restored_pid).await;
    drop(engine);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn prevent_sleep_restarts_helper_after_unexpected_exit() {
    let dir = temp_dir("restart-exit");
    let log = dir.join("keep-awake.log");
    let _env = configure_helper(&log).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();
    engine
        .call("set_prevent_sleep".into(), json!({ "enabled": true }))
        .await
        .expect("reply")
        .result
        .expect("enable prevent_sleep");

    let starts = wait_for_helpers(&log, 1).await;
    let (first_pid, _) = starts[0].clone();
    assert!(process_alive(first_pid), "helper {first_pid} is running");
    let killed = Command::new("kill")
        .arg("-9")
        .arg(first_pid.to_string())
        .status()
        .expect("kill helper");
    assert!(killed.success(), "helper {first_pid} killed");
    wait_for_exit(first_pid).await;

    let starts = wait_for_helpers(&log, 2).await;
    let (restarted_pid, restarted_args) = starts[1].clone();
    assert_ne!(
        first_pid, restarted_pid,
        "a fresh helper replaces the dead one"
    );
    assert_helper_args(&restarted_args);
    assert!(
        process_alive(restarted_pid),
        "restarted helper {restarted_pid} is running"
    );

    engine
        .call("set_prevent_sleep".into(), json!({ "enabled": false }))
        .await
        .expect("reply")
        .result
        .expect("disable prevent_sleep");
    wait_for_exit(restarted_pid).await;
    drop(engine);

    let _ = std::fs::remove_dir_all(&dir);
}
