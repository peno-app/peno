use super::*;
use peno_daemon_api::state::snapshot::StateSnapshot;

type TestServerMessage = ServerMessage<Value>;

fn empty_snapshot() -> StateSnapshot {
    StateSnapshot {
        workspaces: Vec::new(),
        active_workspace: None,
        sessions: Vec::new(),
        agents: Vec::new(),
        default_agent: None,
        default_models: Vec::new(),
        default_permission_modes: Vec::new(),
        remember_last_used: true,
        agent_launch: Vec::new(),
        agent_models: Vec::new(),
        automations: Vec::new(),
        automation_runs: Vec::new(),
        bots: Vec::new(),
        theme: "system".to_owned(),
        language: "auto".to_owned(),
        auto_title_summary: false,
        prevent_sleep: false,
        lan_access: false,
        http_proxy: String::new(),
        http_proxy_bypass: String::new(),
        quotas: Vec::new(),
        quota_refreshing: false,
        quota_enabled_providers: Vec::new(),
        persist_error: None,
        sidebar_width: 240.0,
        follow_up_behavior: FollowUpBehavior::Queue,
    }
}

fn read_client_line(reader: &mut BufReader<TcpStream>) -> DesktopMessage {
    let mut line = String::new();
    reader.read_line(&mut line).expect("read client frame");
    assert!(!line.is_empty(), "client closed connection early");
    serde_json::from_str(&line).expect("valid desktop message")
}

#[test]
fn stale_daemon_is_replaced_during_debug_handshake() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stale daemon");
    let port = listener.local_addr().unwrap().port();
    let dir = crate::test_support::temp_dir("stale-daemon-test");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(peno_daemon_api::local::ENDPOINT_FILE),
        serde_json::to_string(&serde_json::json!({
            "port": port,
            "token": "stale-token",
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();
    let server_dir = dir.to_path_buf();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept stale daemon client");
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let hello = read_client_line(&mut reader);
        assert!(matches!(hello, DesktopMessage::Hello { token } if token == "stale-token"));
        write_frame(
            &mut stream,
            &TestServerMessage::Welcome {
                saved_address: None,
                build: Some("stale-build".to_owned()),
            },
        )
        .unwrap();
        drop(stream);
        let (stream, _) = listener.accept().expect("accept shutdown client");
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let hello = read_client_line(&mut reader);
        assert!(matches!(hello, DesktopMessage::Hello { token } if token == "stale-token"));
        let shutdown = read_client_line(&mut reader);
        assert!(matches!(shutdown, DesktopMessage::Shutdown));
        std::fs::remove_file(server_dir.join(peno_daemon_api::local::ENDPOINT_FILE)).unwrap();
        drop(listener);
    });
    let reader = connect_verified_daemon_blocking(&dir, Duration::from_secs(2), true)
        .expect("debug handshake replaces stale daemon");
    drop(reader);
    server.join().unwrap();
    peno_daemon_api::local::shutdown_blocking(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "current_thread")]
async fn call_method_async_does_not_block_executor_thread() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fake daemon");
    let port = listener.local_addr().unwrap().port();
    let dir = crate::test_support::temp_dir("async-call-test");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(peno_daemon_api::local::ENDPOINT_FILE),
        serde_json::to_string(&serde_json::json!({
            "port": port,
            "token": "test-token",
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept connection");
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let hello = read_client_line(&mut reader);
        assert!(matches!(hello, DesktopMessage::Hello { token } if token == "test-token"));
        write_frame(
            &mut stream,
            &TestServerMessage::Welcome {
                saved_address: None,
                build: Some(peno_daemon_api::transport::BUILD_ID.to_owned()),
            },
        )
        .unwrap();
        let first = read_client_line(&mut reader);
        let call = if matches!(first, DesktopMessage::Environment { .. }) {
            read_client_line(&mut reader)
        } else {
            first
        };
        let DesktopMessage::Call { id, method, .. } = call else {
            panic!("expected Call frame");
        };
        assert_eq!(method, "add_workspace");
        std::thread::sleep(Duration::from_millis(600));
        write_frame(
            &mut stream,
            &TestServerMessage::CallResult {
                id,
                result: Ok(json!(true)),
                snapshot: Some(json!(empty_snapshot())),
            },
        )
        .unwrap();
    });

    let worker = IpcWorker::new(dir.to_path_buf());
    let call_worker = worker.clone();
    let mut future = std::pin::pin!(async move {
        call_worker
            .call("add_workspace", json!({ "path": "/tmp/example" }))
            .await
    });
    let timer = tokio::time::sleep(Duration::from_millis(200));
    tokio::pin!(timer);
    let timer_fired_first = tokio::select! {
        biased;
        _ = &mut timer => true,
        _ = &mut future => false,
    };
    assert!(
        timer_fired_first,
        "executor thread blocked on slow daemon IPC instead of running concurrently"
    );
    let completed = tokio::time::timeout(Duration::from_secs(2), future)
        .await
        .expect("IPC completes after daemon replies")
        .expect("transport succeeds");
    assert_eq!(completed.0, Ok(json!(true)));
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

fn temp_test_dir(tag: &str) -> crate::test_support::TestTemp {
    crate::test_support::temp_dir(&format!("client-{tag}"))
}

fn write_endpoint_for_listener(dir: &Path, listener: &std::net::TcpListener, token: &str) {
    std::fs::create_dir_all(dir).unwrap();
    peno_daemon_api::local::write_endpoint(
        dir,
        &peno_daemon_api::local::Endpoint {
            port: listener.local_addr().unwrap().port(),
            token: token.to_owned(),
            pid: std::process::id(),
        },
    )
    .unwrap();
}

fn accept_subscribed_reader(
    listener: &std::net::TcpListener,
    token: &str,
) -> (TcpStream, BufReader<TcpStream>) {
    let (mut stream, _) = listener.accept().expect("accept subscriber");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    assert!(matches!(
        read_client_line(&mut reader),
        DesktopMessage::Hello { token: got } if got == token
    ));
    write_frame(
        &mut stream,
        &TestServerMessage::Welcome {
            saved_address: None,
            build: Some(peno_daemon_api::transport::BUILD_ID.to_owned()),
        },
    )
    .unwrap();
    assert!(matches!(
        read_client_line(&mut reader),
        DesktopMessage::Subscribe
    ));
    (stream, reader)
}

#[test]
fn call_method_uses_unique_ids_skips_unrelated_replies_and_dedups_environment() {
    let dir = temp_test_dir("rpc-ids");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    write_endpoint_for_listener(&dir, &listener, "rpc-id-token");
    let server = std::thread::spawn(move || {
        let mut ids = Vec::new();
        let mut env_frames = 0_u32;
        let (mut stream, _) = listener.accept().expect("accept rpc client");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        assert!(matches!(
            read_client_line(&mut reader),
            DesktopMessage::Hello { .. }
        ));
        write_frame(
            &mut stream,
            &TestServerMessage::Welcome {
                saved_address: None,
                build: Some(peno_daemon_api::transport::BUILD_ID.to_owned()),
            },
        )
        .unwrap();
        for index in 0..2_u64 {
            let call = loop {
                match read_client_line(&mut reader) {
                    DesktopMessage::Environment { .. } => env_frames += 1,
                    call @ DesktopMessage::Call { .. } => break call,
                    other => panic!("unexpected frame before Call: {other:?}"),
                }
            };
            let DesktopMessage::Call { id, method, .. } = call else {
                unreachable!()
            };
            assert_eq!(method, "ping");
            ids.push(id);
            write_frame(
                &mut stream,
                &TestServerMessage::CallResult {
                    id: id.wrapping_add(10_000),
                    result: Ok(json!("unrelated")),
                    snapshot: Some(json!(empty_snapshot())),
                },
            )
            .unwrap();
            write_frame(
                &mut stream,
                &TestServerMessage::CallResult {
                    id,
                    result: Ok(json!(index)),
                    snapshot: Some(json!(empty_snapshot())),
                },
            )
            .unwrap();
        }
        (ids, env_frames)
    });
    let worker = IpcWorker::new(dir.to_path_buf());
    let (first, _) = worker
        .call_sync("ping", json!({}))
        .expect("first call transport succeeds");
    let (second, _) = worker
        .call_sync("ping", json!({}))
        .expect("second call transport succeeds");
    drop(worker);
    let (ids, env_frames) = server.join().expect("server thread");
    assert_eq!(first, Ok(json!(0)), "must ignore CallResult for another id");
    assert_eq!(
        second,
        Ok(json!(1)),
        "must ignore CallResult for another id"
    );
    assert_ne!(ids[0], ids[1], "each RPC call must use a fresh request id");
    assert_eq!(
        env_frames, 1,
        "Environment is sent once per persistent socket, not per call"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

static RECONNECT_TEST_INPUT: Mutex<Option<(PathBuf, std::sync::mpsc::Sender<String>)>> =
    Mutex::new(None);

#[component]
fn ReconnectProbeRoot() -> impl IntoElement {
    let Some((dir, tx)) = RECONNECT_TEST_INPUT.lock().unwrap().take() else {
        return view();
    };
    let store = Store::build(dir, true);
    spawn(async move {
        let mut phase = 0_u8;
        for _ in 0..1600 {
            timer(Duration::from_millis(25)).await;
            let proxy = store.http_proxy_signal().get();
            let has_error = store.daemon_error_signal().get().is_some();
            if phase == 0 && proxy == "first-proxy" {
                phase = 1;
                let _ = tx.send("initial".to_owned());
            } else if phase == 1 && has_error {
                phase = 2;
                let _ = tx.send("error".to_owned());
            } else if phase == 2 && proxy == "second-proxy" && !has_error {
                let _ = tx.send("recovered".to_owned());
                break;
            }
        }
    });
    view()
}

#[test]
fn subscription_reconnects_after_disconnect_and_reports_daemon_error() {
    let dir = temp_test_dir("reconnect");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    write_endpoint_for_listener(&dir, &listener, "reconnect-token");
    let (drop_first_tx, drop_first_rx) = std::sync::mpsc::channel::<()>();
    let (send_second_tx, send_second_rx) = std::sync::mpsc::channel::<()>();
    let (hold_open_tx, hold_open_rx) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut stream1, reader1) = accept_subscribed_reader(&listener, "reconnect-token");
        let first = StateSnapshot {
            http_proxy: "first-proxy".to_owned(),
            ..empty_snapshot()
        };
        write_frame(
            &mut stream1,
            &TestServerMessage::State {
                snapshot: json!(first),
            },
        )
        .unwrap();
        // Wait until the probe observed the first snapshot before disconnecting,
        // so the reconnect test cannot coalesce the two snapshots.
        drop_first_rx.recv().unwrap();
        drop(reader1);
        drop(stream1);

        let (mut stream2, _reader2) = accept_subscribed_reader(&listener, "reconnect-token");
        send_second_rx.recv().unwrap();
        let second = StateSnapshot {
            http_proxy: "second-proxy".to_owned(),
            ..empty_snapshot()
        };
        write_frame(
            &mut stream2,
            &TestServerMessage::State {
                snapshot: json!(second),
            },
        )
        .unwrap();
        hold_open_rx.recv().unwrap();
    });

    let (tx, rx) = std::sync::mpsc::channel();
    *RECONNECT_TEST_INPUT.lock().unwrap() = Some((dir.to_path_buf(), tx));
    let mut config =
        nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ReconnectProbeRoot>());
    config.data_dir = Some(dir.to_path_buf());
    let app = nsh_testing::Headless::start(config).expect("start headless probe");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(20)).as_deref(),
        Ok("initial"),
        "initial snapshot should arrive"
    );
    drop_first_tx.send(()).unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(20)).as_deref(),
        Ok("error"),
        "subscription disconnect should set daemon_error"
    );
    send_second_tx.send(()).unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(20)).as_deref(),
        Ok("recovered"),
        "client should reconnect, resume snapshots and clear daemon_error"
    );
    hold_open_tx.send(()).unwrap();
    drop(app);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

type PrefsProbeValue = (ThemePreference, f32, LanguagePreference);
static PREFS_TEST_INPUT: Mutex<Option<(PathBuf, std::sync::mpsc::Sender<PrefsProbeValue>)>> =
    Mutex::new(None);

#[component]
fn PrefsProbeRoot() -> impl IntoElement {
    let Some((dir, tx)) = PREFS_TEST_INPUT.lock().unwrap().take() else {
        return view();
    };
    let store = Store::build(dir, false);
    store.theme_signal().set(ThemePreference::Dark);
    store.sidebar_width_signal().set(333.0);
    store.language_signal().set(LanguagePreference::Chinese);
    let snapshot = StateSnapshot {
        theme: "light".to_owned(),
        sidebar_width: 410.0,
        language: "en".to_owned(),
        ..empty_snapshot()
    };
    store.apply_daemon_snapshot(snapshot);
    let _ = tx.send((
        store.theme_signal().get_untracked(),
        store.sidebar_width_signal().get_untracked(),
        store.language_signal().get_untracked(),
    ));
    view()
}

#[test]
fn daemon_snapshot_does_not_overwrite_local_ui_preferences() {
    let dir = temp_test_dir("local-prefs");
    let (tx, rx) = std::sync::mpsc::channel();
    *PREFS_TEST_INPUT.lock().unwrap() = Some((dir.to_path_buf(), tx));
    let mut config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<PrefsProbeRoot>());
    config.data_dir = Some(dir.to_path_buf());
    let app = nsh_testing::Headless::start(config).expect("start headless prefs probe");
    let got = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("prefs probe result");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        got,
        (ThemePreference::Dark, 333.0, LanguagePreference::Chinese)
    );
}

#[test]
fn environment_delta_sends_once_and_skips_unchanged_vars() {
    let vars_a: HashMap<String, String> = [("A".to_owned(), "1".to_owned())].into_iter().collect();
    let stamp_a = EnvStamp {
        port: 1234,
        pid: 99,
        token: "tok".into(),
        vars: vars_a,
    };
    let mut last = None;
    assert!(environment_delta(&mut last, stamp_a.clone()));
    assert!(
        !environment_delta(&mut last, stamp_a.clone()),
        "unchanged env for the same daemon launch is not resent"
    );
    let mut changed_vars = stamp_a.vars.clone();
    changed_vars.insert("B".into(), "2".into());
    assert!(environment_delta(
        &mut last,
        EnvStamp {
            vars: changed_vars,
            ..stamp_a.clone()
        }
    ));
    assert!(environment_delta(
        &mut last,
        EnvStamp {
            port: 4321,
            ..stamp_a
        }
    ));
}

#[test]
fn daemon_dir_uses_canonical_default_and_migrates_legacy_files_once() {
    let root = temp_test_dir("dir-migration");
    let legacy = root.join("legacy-app");
    let canonical = root.join("canonical-daemon");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("state.json"), "{\"marker\":\"legacy\"}").unwrap();
    std::fs::write(legacy.join("automations.json"), "[{\"id\":1}]").unwrap();
    std::fs::write(legacy.join("mobile-settings.json"), "{\"theme\":\"dark\"}").unwrap();

    let resolved = resolve_and_migrate_daemon_dir(None, canonical.clone(), Some(legacy.clone()));
    assert_eq!(resolved, canonical);
    assert_eq!(
        std::fs::read_to_string(canonical.join("state.json")).unwrap(),
        "{\"marker\":\"legacy\"}"
    );
    assert_eq!(
        std::fs::read_to_string(canonical.join("automations.json")).unwrap(),
        "[{\"id\":1}]"
    );
    assert_eq!(
        std::fs::read_to_string(canonical.join("mobile-settings.json")).unwrap(),
        "{\"theme\":\"dark\"}"
    );
    assert!(
        legacy.join("state.json").is_file(),
        "legacy state must remain"
    );

    std::fs::write(canonical.join("state.json"), "canonical-newer").unwrap();
    std::fs::write(legacy.join("state.json"), "legacy-changed").unwrap();
    resolve_and_migrate_daemon_dir(None, canonical.clone(), Some(legacy.clone()));
    assert_eq!(
        std::fs::read_to_string(canonical.join("state.json")).unwrap(),
        "canonical-newer",
        "migration must never overwrite canonical state.json"
    );

    let explicit = root.join("explicit-daemon");
    let resolved_explicit = resolve_and_migrate_daemon_dir(
        Some(std::ffi::OsString::from(explicit.as_os_str())),
        canonical.clone(),
        Some(legacy.clone()),
    );
    assert_eq!(resolved_explicit, explicit);
    assert!(
        !explicit.exists(),
        "explicit NSH_PENO_DAEMON_DIR must not trigger legacy migration"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_test_engines_are_kept_off_the_users_daemon() {
    let temp = std::path::Path::new("/tmp");
    assert!(is_test_engine(None, temp));
    assert!(is_test_engine(Some(&temp.join("nsh-test-42-0")), temp));
    // The e2e suite names its own data directory and drives a daemon there.
    assert!(!is_test_engine(
        Some(&temp.join("default-model-data")),
        temp
    ));
    assert!(!is_test_engine(
        Some(std::path::Path::new(
            "/home/u/.local/share/app.peno.desktop"
        )),
        temp
    ));
}

#[test]
fn reconnect_backoff_is_bounded_exponential_and_resets_after_success() {
    let mut backoff = ReconnectBackoff::default();
    let delays: Vec<Duration> = (0..8).map(|_| backoff.next_delay()).collect();
    assert_eq!(
        delays,
        vec![
            Duration::from_millis(200),
            Duration::from_millis(400),
            Duration::from_millis(800),
            Duration::from_millis(1600),
            Duration::from_millis(3200),
            Duration::from_millis(4000),
            Duration::from_millis(4000),
            Duration::from_millis(4000),
        ]
    );
    backoff.reset();
    assert_eq!(backoff.next_delay(), Duration::from_millis(200));
}

#[test]
fn draft_sync_gate_coalesces_keystrokes_and_dedups_unchanged_drafts() {
    let mut gate = DraftSyncGate::default();
    assert!(!gate.should_send(&ComposerDraft::default()));
    let first = ComposerDraft {
        text: "a".into(),
        ..ComposerDraft::default()
    };
    assert!(gate.should_send(&first));
    assert!(!gate.should_send(&first), "unchanged draft is not resent");
    let second = ComposerDraft {
        text: "ab".into(),
        ..first.clone()
    };
    assert!(gate.should_send(&second));
    gate.mark_consumed();
    assert!(
        !gate.should_send(&ComposerDraft::default()),
        "consumed draft clears back to default without a redundant set_draft"
    );
    assert!(gate.should_send(&first));
}

#[test]
fn draft_sync_gate_debounce_cancels_on_send_and_tracks_generation() {
    let mut gate = DraftSyncGate::default();
    let first = ComposerDraft {
        text: "a".into(),
        ..ComposerDraft::default()
    };
    let due = !gate.pending && gate.should_send(&first);
    assert!(due);
    gate.pending = true;
    gate.generation = 1;
    let second = ComposerDraft {
        text: "ab".into(),
        ..first.clone()
    };
    assert!(
        !(!gate.pending && gate.should_send(&second)),
        "pending sync coalesces further keystrokes"
    );
    assert_eq!(gate.last_sent, first);
    gate.mark_consumed();
    assert!(
        !gate.pending,
        "consuming the draft cancels the pending sync"
    );
    assert_eq!(gate.generation, 2);
    assert!(gate.should_send(&first));
}

struct FakeServerShared {
    send_calls: std::sync::atomic::AtomicUsize,
    releases: Mutex<HashMap<usize, SendOutcome>>,
    snapshot: Mutex<StateSnapshot>,
}

impl FakeServerShared {
    fn new() -> Self {
        Self {
            send_calls: std::sync::atomic::AtomicUsize::new(0),
            releases: Mutex::new(HashMap::new()),
            snapshot: Mutex::new(empty_snapshot()),
        }
    }
}

struct FakeCallServer {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakeCallServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_fake_call_server(
    listener: std::net::TcpListener,
    shared: Arc<FakeServerShared>,
) -> FakeCallServer {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    listener
        .set_nonblocking(true)
        .expect("nonblocking fake listener");
    let thread_stop = stop.clone();
    let handle = std::thread::spawn(move || {
        let conn_handles: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>> =
            Arc::new(Mutex::new(Vec::new()));
        while !thread_stop.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let shared = shared.clone();
                    let stop = thread_stop.clone();
                    let join = std::thread::spawn(move || {
                        stream
                            .set_read_timeout(Some(Duration::from_millis(100)))
                            .ok();
                        let mut reader = BufReader::new(stream);
                        let mut line = String::new();
                        let hello: Option<DesktopMessage> = loop {
                            line.clear();
                            match std::io::BufRead::read_line(&mut reader, &mut line) {
                                Ok(0) => return,
                                Ok(_) => break serde_json::from_str(line.trim()).ok(),
                                Err(error)
                                    if matches!(
                                        error.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    if stop.load(std::sync::atomic::Ordering::SeqCst) {
                                        return;
                                    }
                                }
                                Err(_) => return,
                            }
                        };
                        if !matches!(hello, Some(DesktopMessage::Hello { token }) if token == "draft-token")
                        {
                            return;
                        }
                        if write_frame(
                            reader.get_mut(),
                            &TestServerMessage::Welcome {
                                saved_address: None,
                                build: Some(peno_daemon_api::transport::BUILD_ID.to_owned()),
                            },
                        )
                        .is_err()
                        {
                            return;
                        }
                        loop {
                            if stop.load(std::sync::atomic::Ordering::SeqCst) {
                                return;
                            }
                            line.clear();
                            let n = match std::io::BufRead::read_line(&mut reader, &mut line) {
                                Ok(0) => return,
                                Ok(n) => n,
                                Err(error)
                                    if matches!(
                                        error.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    continue;
                                }
                                Err(_) => return,
                            };
                            if n == 0 {
                                return;
                            }
                            let Ok(message) = serde_json::from_str::<DesktopMessage>(line.trim())
                            else {
                                continue;
                            };
                            if let DesktopMessage::Call { id, method, .. } = message {
                                let result = if method == "send_composer" {
                                    let index = shared
                                        .send_calls
                                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                                        + 1;
                                    let deadline =
                                        std::time::Instant::now() + Duration::from_secs(5);
                                    let outcome = loop {
                                        if let Some(found) =
                                            shared.releases.lock().unwrap().remove(&index)
                                        {
                                            break found;
                                        }
                                        if std::time::Instant::now() > deadline {
                                            break SendOutcome::Rejected {
                                                reason: "test_timeout".into(),
                                            };
                                        }
                                        std::thread::sleep(Duration::from_millis(5));
                                    };
                                    Ok(serde_json::to_value(outcome).unwrap())
                                } else {
                                    Ok(json!(null))
                                };
                                let snapshot = shared.snapshot.lock().unwrap().clone();
                                if write_frame(
                                    reader.get_mut(),
                                    &TestServerMessage::CallResult {
                                        id,
                                        result,
                                        snapshot: Some(json!(snapshot)),
                                    },
                                )
                                .is_err()
                                {
                                    return;
                                }
                            }
                        }
                    });
                    conn_handles.lock().unwrap().push(join);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        for join in conn_handles.lock().unwrap().drain(..) {
            let _ = join.join();
        }
    });
    FakeCallServer {
        stop,
        handle: Some(handle),
    }
}

#[derive(Debug)]
struct SendDraftProbeResult {
    cleared_before_reply: bool,
    still_cleared_after_snapshot: bool,
    restored_on_failure: String,
    second_cleared_before_reply: bool,
    untouched_new_typing_after_failure: String,
    final_draft_empty_after_sent: bool,
    outcomes: Vec<String>,
}

type SendDraftTestInput = (
    PathBuf,
    Arc<FakeServerShared>,
    std::sync::mpsc::Sender<SendDraftProbeResult>,
);
static SEND_DRAFT_TEST_INPUT: Mutex<Option<SendDraftTestInput>> = Mutex::new(None);

#[component]
fn SendDraftProbeRoot() -> impl IntoElement {
    let Some((dir, shared, tx)) = SEND_DRAFT_TEST_INPUT.lock().unwrap().take() else {
        return view();
    };
    let store = Store::build(dir, false);
    let session = store.owner.run(|| SessionModel {
        id: 1,
        history_loading: signal(false),
        meta: signal(SessionMeta {
            title: "New Session".to_owned(),
            title_source: TitleSource::Default,
            title_stage: TitleStage::Seed,
            status: SessionStatus::Idle,
            provider: ProviderKind::Claude,
            session_id: None,
            started: false,
            draft: true,
            model: None,
            permission_mode: PermissionMode::Ask,
            cost_usd: None,
            context_tokens: None,
            context_window: None,
            context_ratio: None,
            updated_at: 0,
            pinned: false,
            archived: false,
            automation_id: None,
            bot_id: None,
            bot_home: false,
        }),
        items: signal(Vec::new()),
        permission: signal(None),
        attention: signal(false),
        models: signal(Vec::new()),
        models_loaded: signal(false),
        permission_modes: signal(Vec::new()),
        draft: signal(ComposerDraft {
            text: "first message".to_owned(),
            ..ComposerDraft::default()
        }),
        slash_commands: signal(Vec::new()),
        stats: signal(SessionStats::default()),
        effort: signal(Default::default()),
        effort_by_model: signal(HashMap::new()),
        title_pending: signal(false),
        active_output: signal(false),
        queue: signal(Vec::new()),
        queue_paused: signal(false),
        can_steer: signal(false),
        steering_id: signal(None),
    });
    drop(store.owner.run(|| {
        spawn(async move {
            let mut outcomes = Vec::new();
            let mut first_fut = std::pin::pin!(store.send_draft_for_session(session, None));
            let cleared_before_reply =
                tokio::time::timeout(Duration::from_millis(200), &mut first_fut)
                    .await
                    .is_err()
                    && shared.send_calls.load(std::sync::atomic::Ordering::SeqCst) == 1
                    && session.draft.get_untracked().is_empty();
            store.apply_daemon_snapshot(empty_snapshot());
            timer(Duration::from_millis(30)).await;
            let still_cleared_after_snapshot = session.draft.get_untracked().is_empty();
            shared.releases.lock().unwrap().insert(
                1,
                SendOutcome::Rejected {
                    reason: "busy".into(),
                },
            );
            let out1 = (&mut first_fut).await;
            outcomes.push(format!("{out1:?}"));
            let restored_on_failure = session.draft.get_untracked().text;

            session.draft.update(|draft| {
                draft.text = "second attempt".to_owned();
            });
            let mut second_fut = std::pin::pin!(store.send_draft_for_session(session, None));
            let second_cleared_before_reply =
                tokio::time::timeout(Duration::from_millis(200), &mut second_fut)
                    .await
                    .is_err()
                    && shared.send_calls.load(std::sync::atomic::Ordering::SeqCst) == 2
                    && session.draft.get_untracked().is_empty();
            session.draft.update(|draft| {
                draft.text = "typed while sending".to_owned();
            });
            shared.releases.lock().unwrap().insert(
                2,
                SendOutcome::Rejected {
                    reason: "busy".into(),
                },
            );
            let out2 = (&mut second_fut).await;
            outcomes.push(format!("{out2:?}"));
            let untouched_new_typing_after_failure = session.draft.get_untracked().text;

            session.draft.update(|draft| {
                draft.text = "third message".to_owned();
            });
            shared.releases.lock().unwrap().insert(3, SendOutcome::Sent);
            let out3 = store.send_draft_for_session(session, None).await;
            outcomes.push(format!("{out3:?}"));
            let final_draft_empty_after_sent = session.draft.get_untracked().is_empty();

            let _ = tx.send(SendDraftProbeResult {
                cleared_before_reply,
                still_cleared_after_snapshot,
                restored_on_failure,
                second_cleared_before_reply,
                untouched_new_typing_after_failure,
                final_draft_empty_after_sent,
                outcomes,
            });
        })
    }));
    view()
}

#[test]
fn send_clears_draft_optimistically_before_reply_and_restores_only_when_still_empty() {
    let dir = temp_test_dir("optimistic-draft");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    write_endpoint_for_listener(&dir, &listener, "draft-token");
    let shared = Arc::new(FakeServerShared::new());
    let server = spawn_fake_call_server(listener, shared.clone());

    let (tx, rx) = std::sync::mpsc::channel();
    *SEND_DRAFT_TEST_INPUT.lock().unwrap() = Some((dir.to_path_buf(), shared, tx));
    let mut config =
        nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<SendDraftProbeRoot>());
    config.data_dir = Some(dir.to_path_buf());
    let app = nsh_testing::Headless::start(config).expect("start headless draft probe");

    let got = rx.recv_timeout(Duration::from_secs(8));
    drop(app);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
    let got = got.expect("draft probe completed");
    assert!(
        got.cleared_before_reply,
        "draft must clear before RPC reply: {got:?}"
    );
    assert!(
        got.still_cleared_after_snapshot,
        "snapshot must not resurrect cleared draft"
    );
    assert_eq!(got.restored_on_failure, "first message");
    assert!(got.second_cleared_before_reply, "{got:?}");
    assert_eq!(
        got.untouched_new_typing_after_failure,
        "typed while sending"
    );
    assert!(got.final_draft_empty_after_sent);
    assert_eq!(
        got.outcomes,
        vec![
            r#"Rejected { reason: "busy" }"#,
            r#"Rejected { reason: "busy" }"#,
            "Sent",
        ]
    );
}
#[tokio::test]
async fn subscription_channel_coalesces_pending_snapshots_to_latest() {
    let (channel, mut rx) = SnapshotChannel::new();
    for width in [1.0_f32, 2.0, 3.0] {
        let mut snapshot = empty_snapshot();
        snapshot.sidebar_width = width;
        assert!(channel.publish(Box::new(snapshot)));
    }
    assert!(rx.has_changed().unwrap());
    let (_, latest) = rx.borrow_and_update().clone().unwrap();
    assert_eq!(latest.sidebar_width, 3.0);
    assert!(
        !rx.has_changed().unwrap(),
        "no intermediate snapshot is queued"
    );

    drop(rx);
    assert!(channel.is_closed());
    assert!(!channel.publish(Box::new(empty_snapshot())));
}
