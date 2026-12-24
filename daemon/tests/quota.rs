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
}

struct MockServer {
    base: String,
    behavior: Arc<Mutex<Behavior>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn new(credits: Reply) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let behavior = Arc::new(Mutex::new(Behavior { credits }));
        let stop = Arc::new(AtomicBool::new(false));
        let server_behavior = Arc::clone(&behavior);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while !server_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let behavior = Arc::clone(&server_behavior);
                        workers.push(std::thread::spawn(move || {
                            use std::io::{Read, Write};
                            let _ = stream.set_nonblocking(false);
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
                            let text = String::from_utf8_lossy(&raw);
                            let path = text
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("");
                            let (status, body) = if path.ends_with("/alpha/billing/subscriptions") {
                                (200, subscription_fixture())
                            } else if path.ends_with("/alpha/billing/credits") {
                                match behavior.lock().unwrap().credits.clone() {
                                    Reply::Ok(body) => (200, body),
                                    Reply::Status(status, body) => (status, body),
                                }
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
            stop,
            thread: Some(thread),
        }
    }

    fn set_credits(&self, reply: Reply) {
        self.behavior.lock().unwrap().credits = reply;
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

fn command_code_quota(snapshot: &peno_daemon::state::snapshot::StateSnapshot) -> ProviderQuota {
    snapshot
        .quotas
        .iter()
        .find(|quota| quota.provider == ProviderKind::CommandCode)
        .cloned()
        .expect("Command Code quota card")
}

async fn wait_for_quota(
    engine: &EngineHandle,
    predicate: impl Fn(&ProviderQuota) -> bool,
) -> ProviderQuota {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut last = None;
    loop {
        if let Some(snapshot) = engine.latest().await {
            let quota = command_code_quota(&snapshot);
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
            if missing && no_signed_out_errors {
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
