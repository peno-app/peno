//! Provider quota refresh through the daemon engine and snapshots.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use peno_daemon::agent::provider::ProviderKind;
use peno_daemon::api::engine::EngineHandle;
use peno_daemon::quota::{CREDITS_WINDOW, ProviderQuota, QuotaError, QuotaStatus};
use serde_json::{Value, json};

static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct QuotaEnv {
    _guard: tokio::sync::MutexGuard<'static, ()>,
}

const ISOLATED_ENV: &[&str] = &[
    "NSH_PENO_HOME",
    "NSH_PENO_NO_STATE",
    "NSH_PENO_COMMANDCODE_API",
    "NSH_PENO_COMMANDCODE_AUTH",
    "NSH_PENO_QODER_AUTH_DIR",
    "NSH_PENO_CODEBUDDY_AUTH",
    "NSH_PENO_CLAUDE_AUTH",
    "NSH_PENO_CODEX_AUTH",
    "NSH_ANTIGRAVITY_BIN",
    "NSH_PENO_OPENCODE_AUTH",
    "NSH_PENO_DSH_CREDENTIALS",
    "NSH_PENO_DEEPSEEK_API",
];

impl Drop for QuotaEnv {
    fn drop(&mut self) {
        // SAFETY: tests holding ENV are serialized.
        unsafe {
            for name in ISOLATED_ENV {
                std::env::remove_var(name);
            }
        }
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nsh-daemon-quota-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn credits_fixture(monthly_credits: f64) -> Value {
    json!({
        "credits": {
            "monthlyCredits": monthly_credits,
            "purchasedCredits": 0,
            "freeCredits": 0
        },
        "windowLimits": {
            "limited": true,
            "fiveHour": {"used": 0, "cap": 3, "resetAt": 0},
            "weekly": {"used": 0.7286854214, "cap": 6, "resetAt": 1798633535292u64}
        }
    })
}

fn dsh_balance_fixture() -> Value {
    json!({
        "is_available": true,
        "balance_infos": [
            {"currency": "CNY", "total_balance": "12.00"}
        ]
    })
}

fn write_dsh_credentials(path: &Path) {
    std::fs::write(
        path,
        "version: 1\nrefs:\n  DEEPSEEK_API_KEY: test-dsh-key\n",
    )
    .unwrap();
}

fn subscription_fixture() -> Value {
    json!({
        "success": true,
        "data": {
            "status": "active",
            "planId": "individual-go-v1",
            "currentPeriodEnd": "2027-01-09T08:13:57.000Z"
        }
    })
}

fn write_auth(path: &Path) {
    std::fs::write(
        path,
        json!({"apiKey": "test-api-key", "userName": "Test User"}).to_string(),
    )
    .unwrap();
}

#[derive(Clone)]
enum Reply {
    Ok(Value),
    Status(u16, Value),
}

#[derive(Clone)]
struct Behavior {
    credits: Reply,
    credits_delay: Duration,
}

struct MockServer {
    base: String,
    behavior: Arc<Mutex<Behavior>>,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn new(credits: Reply) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let behavior = Arc::new(Mutex::new(Behavior {
            credits,
            credits_delay: Duration::ZERO,
        }));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let server_behavior = Arc::clone(&behavior);
        let server_requests = Arc::clone(&requests);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while !server_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let behavior = Arc::clone(&server_behavior);
                        let requests = Arc::clone(&server_requests);
                        workers.push(std::thread::spawn(move || {
                            use std::io::{Read, Write};
                            let _ = stream.set_nonblocking(false);
                            let mut requests_guard = requests.lock().unwrap();
                            fn read_head(stream: &mut std::net::TcpStream) -> Vec<u8> {
                                let mut raw = Vec::new();
                                let mut buffer = [0u8; 1024];
                                while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
                                    match stream.read(&mut buffer) {
                                        Ok(0) => break,
                                        Ok(read) => raw.extend_from_slice(&buffer[..read]),
                                        Err(error)
                                            if error.kind() == std::io::ErrorKind::Interrupted =>
                                        {
                                            continue;
                                        }
                                        Err(_) => break,
                                    }
                                }
                                raw
                            }
                            let mut raw = read_head(&mut stream);
                            let mut text = String::from_utf8_lossy(&raw);
                            let mut path = text
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("")
                                .to_owned();
                            if text.starts_with("CONNECT ") {
                                requests_guard.push(path.clone());
                                drop(requests_guard);
                                let _ = stream.write_all(
                                    b"HTTP/1.1 200 Connection Established\r\n\r\n",
                                );
                                let _ = stream.flush();
                                raw = read_head(&mut stream);
                                text = String::from_utf8_lossy(&raw);
                                path = text
                                    .lines()
                                    .next()
                                    .and_then(|line| line.split_whitespace().nth(1))
                                    .unwrap_or("")
                                    .to_owned();
                                requests_guard = requests.lock().unwrap();
                            }
                            requests_guard.push(path.clone());
                            drop(requests_guard);
                            let (status, body) = if path.ends_with("/alpha/billing/subscriptions") {
                                (200, subscription_fixture())
                            } else if path.ends_with("/alpha/billing/credits") {
                                let (reply, delay) = {
                                    let behavior = behavior.lock().unwrap();
                                    (behavior.credits.clone(), behavior.credits_delay)
                                };
                                if !delay.is_zero() {
                                    std::thread::sleep(delay);
                                }
                                match reply {
                                    Reply::Ok(body) => (200, body),
                                    Reply::Status(status, body) => (status, body),
                                }
                            } else if path.ends_with("/user/balance") {
                                (200, dsh_balance_fixture())
                            } else {
                                (404, json!({"error": "not found"}))
                            };
                            let body = body.to_string();
                            let response = format!(
                                "HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        }));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for worker in workers {
                let _ = worker.join();
            }
        });
        Self {
            base,
            behavior,
            requests,
            stop,
            thread: Some(thread),
        }
    }

    fn set_credits(&self, reply: Reply) {
        self.behavior.lock().unwrap().credits = reply;
    }

    fn set_credits_delay(&self, delay: Duration) {
        self.behavior.lock().unwrap().credits_delay = delay;
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn configure_quota_env(auth_path: &Path, api_base: &str) -> QuotaEnv {
    let guard = ENV.lock().await;
    let home = auth_path.parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: tests holding ENV are serialized.
    unsafe {
        std::env::set_var("NSH_PENO_NO_STATE", "1");
        std::env::set_var("NSH_PENO_HOME", &home);
        std::env::set_var("NSH_PENO_COMMANDCODE_AUTH", auth_path);
        std::env::set_var("NSH_PENO_COMMANDCODE_API", api_base);
        std::env::set_var("NSH_PENO_QODER_AUTH_DIR", home.join("missing-qoder"));
        std::env::set_var("NSH_PENO_CODEBUDDY_AUTH", home.join("missing-codebuddy"));
        std::env::set_var("NSH_PENO_CLAUDE_AUTH", home.join("missing-claude"));
        std::env::set_var("NSH_PENO_CODEX_AUTH", home.join("missing-codex"));
        std::env::set_var("NSH_ANTIGRAVITY_BIN", home.join("missing-agy"));
        std::env::set_var("NSH_PENO_OPENCODE_AUTH", home.join("missing-opencode"));
        std::env::set_var("NSH_PENO_DSH_CREDENTIALS", home.join("missing-dsh"));
    }
    QuotaEnv { _guard: guard }
}

fn provider_quota(
    snapshot: &peno_daemon::state::snapshot::StateSnapshot,
    provider: ProviderKind,
) -> Option<ProviderQuota> {
    snapshot
        .quotas
        .iter()
        .find(|quota| quota.provider == provider)
        .cloned()
}

fn command_code_quota(snapshot: &peno_daemon::state::snapshot::StateSnapshot) -> ProviderQuota {
    provider_quota(snapshot, ProviderKind::CommandCode).expect("Command Code quota card")
}

async fn wait_for_provider(
    engine: &EngineHandle,
    provider: ProviderKind,
    predicate: impl Fn(&ProviderQuota) -> bool,
) -> ProviderQuota {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut last = None;
    loop {
        if let Some(snapshot) = engine.latest().await
            && let Some(quota) = provider_quota(&snapshot, provider)
        {
            if predicate(&quota) {
                return quota;
            }
            last = Some(quota);
        }
        assert!(
            Instant::now() < deadline,
            "quota did not reach expected state; last={last:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn wait_for_quota(
    engine: &EngineHandle,
    predicate: impl Fn(&ProviderQuota) -> bool,
) -> ProviderQuota {
    wait_for_provider(engine, ProviderKind::CommandCode, predicate).await
}

#[tokio::test]
async fn engine_refreshes_quota_keeps_stale_windows_on_error_and_recovers() {
    let dir = temp_dir("refresh");
    let auth = dir.join("auth.json");
    write_auth(&auth);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = configure_quota_env(&auth, &server.base).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    let ready = wait_for_quota(&engine, |quota| quota.status == QuotaStatus::Ready).await;
    assert_eq!(ready.plan.as_deref(), Some("Go"));
    assert_eq!(ready.account.as_deref(), Some("Test User"));
    assert_eq!(ready.windows.len(), 3, "{:?}", ready.windows);
    let credits = ready
        .windows
        .iter()
        .find(|window| window.id == CREDITS_WINDOW)
        .expect("credits window");
    assert_eq!(credits.limit, Some(10.0));
    assert_eq!(credits.remaining, Some(3.9974811513));
    let updated_at = ready.updated_at_ms.expect("updated timestamp");

    server.set_credits(Reply::Status(503, json!({"error": "down"})));
    let reply = engine
        .call("refresh_quotas".into(), json!({}))
        .await
        .expect("refresh reply");
    reply.result.expect("refresh_quotas");
    let loading = command_code_quota(&reply.snapshot);
    assert_eq!(reply.snapshot.quotas.len(), 1, "no signed-out placeholders");
    assert!(reply.snapshot.quota_refreshing);
    assert_eq!(loading.status, QuotaStatus::Loading);
    assert_eq!(
        loading.windows.len(),
        3,
        "old windows stay while refreshing"
    );

    let failed = wait_for_quota(&engine, |quota| quota.status == QuotaStatus::Error).await;
    assert_eq!(failed.error, Some(QuotaError::Http { status: 503 }));
    assert_eq!(failed.plan.as_deref(), Some("Go"));
    assert_eq!(failed.windows.len(), 3, "stale windows stay visible");
    assert_eq!(failed.updated_at_ms, Some(updated_at));

    server.set_credits(Reply::Ok(credits_fixture(2.5)));
    engine
        .call("refresh_quotas".into(), json!({}))
        .await
        .expect("recovery reply")
        .result
        .expect("refresh_quotas");
    let recovered = wait_for_quota(&engine, |quota| quota.status == QuotaStatus::Ready).await;
    assert!(recovered.error.is_none());
    let credits = recovered
        .windows
        .iter()
        .find(|window| window.id == CREDITS_WINDOW)
        .expect("credits window");
    assert_eq!(credits.remaining, Some(2.5));
    assert!((credits.used_percent.expect("percent") - 75.0).abs() < 0.001);

    drop(engine);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn configured_account_without_a_display_name_loads_fails_and_signs_out_on_both_clients() {
    use peno_protocol::app::{Command, QuotaStatus as PhoneStatus, View};
    let dir = temp_dir("account-discovery");
    let auth = dir.join("auth.json");
    std::fs::write(&auth, json!({"apiKey": "test-key"}).to_string()).unwrap();
    let server = MockServer::new(Reply::Status(503, json!({"error":"down"})));
    server.set_credits_delay(Duration::from_millis(450));
    let _env = configure_quota_env(&auth, &server.base).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let snapshot = engine.latest().await.unwrap();
        assert!(
            snapshot
                .quotas
                .iter()
                .all(|q| q.provider == ProviderKind::CommandCode)
        );
        if let Some(card) = snapshot.quotas.first() {
            assert_eq!(card.status, QuotaStatus::Loading);
            assert!(card.account.is_none() && card.windows.is_empty());
            break;
        }
        assert!(snapshot.quota_refreshing && Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let View::Usage { quotas, .. } = engine.mobile_usage_view().await.unwrap() else {
        panic!()
    };
    assert_eq!(quotas.len(), 1);
    assert_eq!(quotas[0].status, PhoneStatus::Loading);
    let failed = wait_for_quota(&engine, |q| q.status == QuotaStatus::Error).await;
    assert_eq!(failed.error, Some(QuotaError::Http { status: 503 }));
    let View::Usage { quotas, .. } = engine.mobile_usage_view().await.unwrap() else {
        panic!()
    };
    assert_eq!(quotas.len(), 1);
    assert_eq!(quotas[0].provider, "commandcode");
    assert_eq!(quotas[0].status, PhoneStatus::Error);
    std::fs::remove_file(auth).unwrap();
    let reply = engine
        .mobile_command(1, Command::RefreshQuotas { provider: None })
        .await
        .unwrap();
    let View::Usage { quotas, .. } = reply.view else {
        panic!()
    };
    assert_eq!(quotas.len(), 1);
    while engine.latest().await.unwrap().quota_refreshing {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.latest().await.unwrap().quotas.is_empty());
    let View::Usage {
        quotas,
        provider_icons,
        ..
    } = engine.mobile_usage_view().await.unwrap()
    else {
        panic!()
    };
    assert!(quotas.is_empty() && provider_icons.is_empty());
    drop(engine);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn engine_omits_command_code_signed_out_card() {
    let dir = temp_dir("signed-out");
    let auth = dir.join("missing-auth.json");
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = configure_quota_env(&auth, &server.base).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut last = None;
    loop {
        if let Some(snapshot) = engine.latest().await {
            let missing = snapshot
                .quotas
                .iter()
                .all(|quota| quota.provider != ProviderKind::CommandCode);
            let no_signed_out_errors = snapshot
                .quotas
                .iter()
                .all(|quota| quota.error != Some(QuotaError::NotSignedIn));
            assert!(
                missing && no_signed_out_errors,
                "no placeholder during discovery"
            );
            if !snapshot.quota_refreshing {
                assert!(snapshot.quotas.is_empty());
                break;
            }
            last = Some(snapshot.quotas.clone());
        }
        assert!(
            Instant::now() < deadline,
            "signed-out quota cards were not removed; last={last:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    drop(engine);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn provider_refresh_only_fetches_target_and_coalesces_repeats() {
    let dir = temp_dir("provider-refresh");
    let auth = dir.join("auth.json");
    write_auth(&auth);
    let dsh = dir.join("dsh-credentials.yaml");
    write_dsh_credentials(&dsh);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = configure_quota_env(&auth, &server.base).await;
    // SAFETY: tests holding ENV are serialized.
    unsafe {
        std::env::set_var("NSH_PENO_DSH_CREDENTIALS", &dsh);
        std::env::set_var("NSH_PENO_DEEPSEEK_API", &server.base);
    }
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    wait_for_quota(&engine, |quota| quota.status == QuotaStatus::Ready).await;
    let dsh_ready = wait_for_provider(&engine, ProviderKind::Dsh, |quota| {
        quota.status == QuotaStatus::Ready
    })
    .await;
    let dsh_updated = dsh_ready.updated_at_ms;
    let baseline = server.requests().len();

    server.set_credits(Reply::Ok(credits_fixture(2.5)));
    server.set_credits_delay(Duration::from_millis(300));
    let reply = engine
        .call("refresh_quotas".into(), json!({"provider": "commandcode"}))
        .await
        .expect("refresh reply");
    reply.result.expect("refresh_quotas");
    let loading = provider_quota(&reply.snapshot, ProviderKind::CommandCode).expect("card");
    assert_eq!(loading.status, QuotaStatus::Loading);
    assert_eq!(
        loading.windows.len(),
        3,
        "old windows stay while refreshing"
    );
    let dsh_during = provider_quota(&reply.snapshot, ProviderKind::Dsh).expect("dsh card");
    assert_eq!(dsh_during.status, QuotaStatus::Ready);
    assert_eq!(dsh_during.updated_at_ms, dsh_updated);

    for _ in 0..4 {
        let reply = engine
            .call("refresh_quotas".into(), json!({"provider": "commandcode"}))
            .await
            .expect("repeat reply");
        reply.result.expect("repeat refresh_quotas");
        let card = provider_quota(&reply.snapshot, ProviderKind::CommandCode).expect("card");
        assert_eq!(card.status, QuotaStatus::Loading);
    }

    let refreshed = wait_for_quota(&engine, |quota| {
        quota.status == QuotaStatus::Ready
            && quota
                .windows
                .iter()
                .any(|window| window.id == CREDITS_WINDOW && window.remaining == Some(2.5))
    })
    .await;
    assert!(refreshed.error.is_none());
    let dsh_after = wait_for_provider(&engine, ProviderKind::Dsh, |quota| {
        quota.status == QuotaStatus::Ready
    })
    .await;
    assert_eq!(dsh_after.updated_at_ms, dsh_updated);

    let requests = server.requests();
    let refreshed_requests = &requests[baseline..];
    assert_eq!(
        refreshed_requests
            .iter()
            .filter(|path| path.ends_with("/alpha/billing/credits"))
            .count(),
        1,
        "{refreshed_requests:?}"
    );
    assert_eq!(
        refreshed_requests
            .iter()
            .filter(|path| path.ends_with("/alpha/billing/subscriptions"))
            .count(),
        1,
        "{refreshed_requests:?}"
    );
    assert!(
        refreshed_requests
            .iter()
            .all(|path| path.starts_with("/alpha/billing/")),
        "only Command Code should be fetched: {refreshed_requests:?}"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        server.requests().len(),
        requests.len(),
        "repeated clicks while loading must not queue another refresh"
    );

    server.set_credits(Reply::Ok(credits_fixture(1.5)));
    let full_baseline = server.requests().len();
    let reply = engine
        .call("refresh_quotas".into(), json!({}))
        .await
        .expect("full refresh reply");
    reply.result.expect("full refresh_quotas");
    for _ in 0..3 {
        let reply = engine
            .call("refresh_quotas".into(), json!({}))
            .await
            .expect("repeat full refresh reply");
        reply.result.expect("repeat full refresh_quotas");
        assert_eq!(
            provider_quota(&reply.snapshot, ProviderKind::CommandCode)
                .expect("card")
                .status,
            QuotaStatus::Loading
        );
        assert_eq!(
            provider_quota(&reply.snapshot, ProviderKind::Dsh)
                .expect("dsh card")
                .status,
            QuotaStatus::Loading
        );
    }
    wait_for_quota(&engine, |quota| {
        quota.status == QuotaStatus::Ready
            && quota
                .windows
                .iter()
                .any(|window| window.id == CREDITS_WINDOW && window.remaining == Some(1.5))
    })
    .await;
    wait_for_provider(&engine, ProviderKind::Dsh, |quota| {
        quota.status == QuotaStatus::Ready
    })
    .await;
    let requests = server.requests();
    let full_requests = &requests[full_baseline..];
    assert_eq!(
        full_requests
            .iter()
            .filter(|path| path.ends_with("/alpha/billing/credits"))
            .count(),
        1,
        "{full_requests:?}"
    );
    assert_eq!(
        full_requests
            .iter()
            .filter(|path| path.ends_with("/user/balance"))
            .count(),
        1,
        "{full_requests:?}"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        server.requests().len(),
        requests.len(),
        "repeated full refreshes while loading must not queue another batch"
    );

    drop(engine);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn engine_routes_quota_requests_through_configured_http_proxy() {
    let dir = temp_dir("proxy");
    let auth = dir.join("auth.json");
    write_auth(&auth);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    std::fs::write(
        dir.join("state.json"),
        json!({ "http_proxy": server.base }).to_string(),
    )
    .unwrap();
    let _env = configure_quota_env(&auth, "http://commandcode.invalid").await;
    // SAFETY: the quota integration tests are serialized by ENV.
    unsafe { std::env::remove_var("NSH_PENO_NO_STATE") };
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    let ready = wait_for_quota(&engine, |quota| quota.status == QuotaStatus::Ready).await;
    assert_eq!(ready.plan.as_deref(), Some("Go"), "{ready:?}");
    let snapshot = engine.latest().await.expect("snapshot");
    assert_eq!(snapshot.http_proxy, server.base);
    let requests = server.requests();
    assert!(
        requests
            .iter()
            .filter(|path| path.as_str() == "commandcode.invalid:80")
            .count()
            >= 1,
        "proxy should receive CONNECT for the target host: {requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|path| path.ends_with("/alpha/billing/credits")),
        "proxy should receive the tunneled quota request: {requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|path| path.ends_with("/alpha/billing/subscriptions")),
        "{requests:?}"
    );

    let reply = engine
        .call("set_http_proxy".into(), json!({ "value": "not a proxy" }))
        .await
        .expect("invalid proxy reply");
    assert!(reply.result.is_err(), "invalid proxy URL must be rejected");

    let reply = engine
        .call("set_http_proxy".into(), json!({ "value": server.base }))
        .await
        .expect("same proxy reply");
    reply.result.expect("set_http_proxy");
    let reply = engine
        .call(
            "set_http_proxy_bypass".into(),
            json!({ "value": "*.internal;localhost" }),
        )
        .await
        .expect("bypass reply");
    reply.result.expect("set_http_proxy_bypass");
    assert_eq!(reply.snapshot.http_proxy_bypass, "*.internal,localhost");
    let saved = std::fs::read_to_string(dir.join("state.json")).unwrap();
    assert!(saved.contains("*.internal,localhost"), "{saved}");

    drop(engine);
    let _ = std::fs::remove_dir_all(dir);
}
