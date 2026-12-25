//! Usage page: Command Code quota cards, refresh and stale-error states.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use super::support::*;

#[derive(Clone)]
enum Reply {
    Ok(Value),
    Status(u16, Value),
}

struct MockServer {
    base: String,
    credits: Arc<Mutex<Reply>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn new(credits: Reply) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let credits = Arc::new(Mutex::new(credits));
        let stop = Arc::new(AtomicBool::new(false));
        let server_credits = Arc::clone(&credits);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while !server_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let credits = Arc::clone(&server_credits);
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
                                match credits.lock().unwrap().clone() {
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
            credits,
            stop,
            thread: Some(thread),
        }
    }

    fn set_credits(&self, reply: Reply) {
        *self.credits.lock().unwrap() = reply;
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
            {"currency": "CNY", "total_balance": "3.35", "granted_balance": "0.00", "topped_up_balance": "3.35"},
            {"currency": "USD", "total_balance": "5.00", "granted_balance": "0.00", "topped_up_balance": "5.00"}
        ]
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

fn write_auth(dir: &Path) -> PathBuf {
    let path = dir.join("commandcode-auth.json");
    std::fs::write(
        &path,
        json!({"apiKey": "test-api-key", "userName": "Test User"}).to_string(),
    )
    .unwrap();
    path
}

fn write_dsh_credentials(dir: &Path) -> PathBuf {
    let path = dir.join("dsh-credentials.yaml");
    std::fs::write(
        &path,
        "version: 1\nrefs:\n  DEEPSEEK_API_KEY: test-dsh-key\n",
    )
    .unwrap();
    path
}

struct EnvCleanup;

impl Drop for EnvCleanup {
    fn drop(&mut self) {
        // SAFETY: tests hold ENV_LOCK.
        unsafe {
            std::env::remove_var("NSH_PENO_COMMANDCODE_API");
            std::env::remove_var("NSH_PENO_COMMANDCODE_AUTH");
            std::env::remove_var("NSH_PENO_DEEPSEEK_API");
            std::env::remove_var("NSH_PENO_DSH_CREDENTIALS");
        }
    }
}

#[test]
fn usage_page_loads_command_code_quota_and_refreshes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("usage");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let dir = std::env::temp_dir().join(format!("nsh-peno-usage-fixture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let auth = write_auth(&dir);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = EnvCleanup;
    // SAFETY: tests hold ENV_LOCK.
    unsafe {
        std::env::set_var("NSH_PENO_COMMANDCODE_API", &server.base);
        std::env::set_var("NSH_PENO_COMMANDCODE_AUTH", &auth);
    }

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    let node = app
        .screen()
        .accessibility(Some("id:usage-open"))
        .unwrap()
        .expect("sidebar usage entry");
    assert!(node.selected, "sidebar entry is highlighted on the page");
    app.wait_for("3.9975 / 10 credits").unwrap();
    app.wait_for("id:usage-card-commandcode").unwrap();
    let texts = app.screen().texts();
    assert!(texts.contains(&"Usage"), "{texts:?}");
    assert!(texts.contains(&"Go"), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Test User · Updated ")),
        "{texts:?}"
    );
    assert!(texts.contains(&"60% used · 40% remaining"), "{texts:?}");
    assert!(texts.contains(&"12% used · 88% remaining"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text.contains("Resets in")),
        "{texts:?}"
    );

    server.set_credits(Reply::Ok(credits_fixture(2.5)));
    app.press("id:usage-refresh").unwrap();
    app.wait_for("2.5 / 10 credits").unwrap();
    app.wait_for("75% used · 25% remaining").unwrap();

    server.set_credits(Reply::Status(503, json!({"error": "down"})));
    app.press("id:usage-refresh").unwrap();
    app.wait_for("id:usage-error").unwrap();
    app.wait_for("Command Code returned an error (HTTP 503). Try again later.")
        .unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"2.5 / 10 credits"),
        "stale credits stay visible: {texts:?}"
    );

    app.press("id:usage-open").unwrap();
    app.wait_for_gone("id:usage-window", Duration::from_secs(2))
        .unwrap();
    app.wait_for("New Session").unwrap();

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn usage_page_shows_multiple_provider_cards() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("usage-multi");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let dir = std::env::temp_dir().join(format!(
        "nsh-peno-usage-multi-fixture-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let auth = write_auth(&dir);
    let dsh_credentials = write_dsh_credentials(&dir);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = EnvCleanup;
    // SAFETY: tests hold ENV_LOCK.
    unsafe {
        std::env::set_var("NSH_PENO_COMMANDCODE_API", &server.base);
        std::env::set_var("NSH_PENO_COMMANDCODE_AUTH", &auth);
        std::env::set_var("NSH_PENO_DEEPSEEK_API", &server.base);
        std::env::set_var("NSH_PENO_DSH_CREDENTIALS", &dsh_credentials);
    }

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    app.wait_for("id:usage-card-commandcode").unwrap();
    app.wait_for("id:usage-card-dsh").unwrap();
    app.wait_for("id:usage-window-commandcode-credits").unwrap();
    app.wait_for("id:usage-window-dsh-balance_cny").unwrap();

    let texts = app.screen().texts();
    assert!(texts.contains(&"DeepSeek Harness"), "{texts:?}");
    assert!(texts.contains(&"Balance (CNY)"), "{texts:?}");
    assert!(texts.contains(&"¥3.35"), "{texts:?}");
    assert!(texts.contains(&"Balance (USD)"), "{texts:?}");
    assert!(texts.contains(&"$5"), "{texts:?}");
    assert!(texts.contains(&"3.9975 / 10 credits"), "{texts:?}");
    assert!(
        texts.contains(&"60%"),
        "sidebar headline max percent: {texts:?}"
    );

    let bounds = |selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let command_code = bounds("id:usage-card-commandcode");
    let dsh = bounds("id:usage-card-dsh");
    assert!(
        (command_code.origin.y.0 - dsh.origin.y.0).abs() <= 1.0,
        "cards should share the first grid row: {command_code:?} {dsh:?}"
    );
    assert!(
        dsh.origin.x.0 >= command_code.origin.x.0 + command_code.size.width.0 - 1.0,
        "cards should sit side by side: {command_code:?} {dsh:?}"
    );
    assert!(
        command_code.size.width.0 < 500.0 && dsh.size.width.0 < 500.0,
        "cards should stay near half width: {command_code:?} {dsh:?}"
    );

    let _ = std::fs::remove_dir_all(dir);
}
