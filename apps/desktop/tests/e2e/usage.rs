//! Usage page: Command Code quota cards, refresh and stale-error states.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use nsh_core::prelude::*;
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
    credits_delay: Arc<Mutex<Duration>>,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn new(credits: Reply) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let credits = Arc::new(Mutex::new(credits));
        let credits_delay = Arc::new(Mutex::new(Duration::ZERO));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let server_credits = Arc::clone(&credits);
        let server_credits_delay = Arc::clone(&credits_delay);
        let server_requests = Arc::clone(&requests);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while !server_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let credits = Arc::clone(&server_credits);
                        let credits_delay = Arc::clone(&server_credits_delay);
                        let requests = Arc::clone(&server_requests);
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
                                .unwrap_or("")
                                .to_owned();
                            requests.lock().unwrap().push(path.clone());
                            let (status, body) = if path.ends_with("/alpha/billing/subscriptions") {
                                (200, subscription_fixture())
                            } else if path.ends_with("/alpha/billing/credits") {
                                let delay = *credits_delay.lock().unwrap();
                                if !delay.is_zero() {
                                    std::thread::sleep(delay);
                                }
                                match credits.lock().unwrap().clone() {
                                    Reply::Ok(body) => (200, body),
                                    Reply::Status(status, body) => (status, body),
                                }
                            } else if path.ends_with("/user/balance") {
                                (200, dsh_balance_fixture())
                            } else if path.ends_with("/backend-api/wham/usage") {
                                (200, codex_usage_fixture())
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
            credits_delay,
            requests,
            stop,
            thread: Some(thread),
        }
    }

    fn set_credits(&self, reply: Reply) {
        *self.credits.lock().unwrap() = reply;
    }

    fn set_credits_delay(&self, delay: Duration) {
        *self.credits_delay.lock().unwrap() = delay;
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

fn codex_usage_fixture() -> Value {
    json!({
        "plan_type": "pro",
        "rate_limit": {
            "primary_window": {
                "used_percent": 12,
                "limit_window_seconds": 18000,
                "reset_at": 1_800_000_000u64
            },
            "secondary_window": {
                "used_percent": 45,
                "limit_window_seconds": 604800,
                "reset_at": 1_800_604_800u64
            }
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

fn write_codex_auth(dir: &Path) -> PathBuf {
    let path = dir.join("codex-auth.json");
    std::fs::write(
        &path,
        json!({
            "auth_mode": "chatgpt",
            "tokens": {"access_token": "test-codex-token"}
        })
        .to_string(),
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
            std::env::remove_var("NSH_PENO_CODEX_API");
            std::env::remove_var("NSH_PENO_CODEX_AUTH");
        }
    }
}

#[test]
fn usage_page_loads_command_code_quota_and_refreshes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app_with_os("usage", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let dir = temp_dir("usage-fixture");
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
    assert!(!app.screen().matches("id:usage-card-claude").unwrap());
    assert!(!app.screen().matches("id:sidebar-usage-codex").unwrap());
    let node = app
        .screen()
        .accessibility(Some("id:usage-open"))
        .unwrap()
        .expect("sidebar usage entry");
    assert!(node.selected, "sidebar entry is highlighted on the page");
    app.wait_until(
        "usage refresh is ready after startup fetch",
        Duration::from_secs(10),
        |screen| screen.enabled("id:usage-refresh").unwrap_or(false),
    )
    .unwrap();
    server.set_credits_delay(Duration::from_millis(450));
    app.press("id:usage-refresh").unwrap();
    app.wait_for("id:usage-card-commandcode >> id:usage-loading")
        .unwrap();
    assert!(!app.screen().matches("id:usage-card-claude").unwrap());
    assert!(!app.screen().matches("id:sidebar-usage-codex").unwrap());
    assert!(!app.screen().enabled("id:usage-refresh").unwrap());
    server.set_credits_delay(Duration::ZERO);
    app.wait_for("3.9975 / 10 credits").unwrap();
    app.wait_for("id:usage-card-commandcode").unwrap();
    app.hover("id:usage-refresh").unwrap();
    app.wait_until(
        "global refresh shows hover background",
        Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:usage-refresh")
                .ok()
                .flatten()
                .is_some_and(|style| style.background_color.is_some())
        },
    )
    .unwrap();
    let texts = app.screen().texts();
    assert!(texts.contains(&"Usage"), "{texts:?}");
    assert!(texts.contains(&"Go"), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Test User · Updated ")),
        "{texts:?}"
    );
    assert!(texts.contains(&"Used"), "{texts:?}");
    assert!(texts.contains(&"60%"), "{texts:?}");
    assert!(texts.contains(&"12%"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text.contains("Resets in")),
        "{texts:?}"
    );

    server.set_credits(Reply::Ok(credits_fixture(2.5)));
    app.press("id:usage-refresh").unwrap();
    app.wait_for("2.5 / 10 credits").unwrap();
    app.wait_for("id:usage-card-commandcode >> text:75%")
        .unwrap();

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

    let dir = temp_dir("usage-multi-fixture");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let auth = write_auth(&dir);
    let dsh_credentials = write_dsh_credentials(&dir);
    let codex_auth = write_codex_auth(&dir);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = EnvCleanup;
    // SAFETY: tests hold ENV_LOCK.
    unsafe {
        std::env::set_var("NSH_PENO_COMMANDCODE_API", &server.base);
        std::env::set_var("NSH_PENO_COMMANDCODE_AUTH", &auth);
        std::env::set_var("NSH_PENO_DEEPSEEK_API", &server.base);
        std::env::set_var("NSH_PENO_DSH_CREDENTIALS", &dsh_credentials);
        std::env::set_var("NSH_PENO_CODEX_API", &server.base);
        std::env::set_var("NSH_PENO_CODEX_AUTH", &codex_auth);
    }

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    app.wait_until(
        "usage refresh is ready after startup fetch",
        Duration::from_secs(10),
        |screen| screen.enabled("id:usage-refresh").unwrap_or(false),
    )
    .unwrap();
    app.press("id:usage-refresh").unwrap();
    app.wait_for("id:usage-card-codex").unwrap();
    app.wait_for("id:usage-card-commandcode").unwrap();
    app.wait_for("id:usage-card-dsh").unwrap();
    app.wait_for("id:usage-window-commandcode-credits").unwrap();
    app.wait_for("id:usage-window-dsh-balance_cny").unwrap();

    let texts = app.screen().texts();
    assert!(texts.contains(&"Codex"), "{texts:?}");
    assert!(texts.contains(&"12%"), "{texts:?}");
    assert!(texts.contains(&"45%"), "{texts:?}");
    assert!(texts.contains(&"DeepSeek Harness"), "{texts:?}");
    assert!(texts.contains(&"Balance (CNY)"), "{texts:?}");
    assert!(texts.contains(&"¥3.35"), "{texts:?}");
    assert!(texts.contains(&"Balance (USD)"), "{texts:?}");
    assert!(texts.contains(&"$5"), "{texts:?}");
    assert!(texts.contains(&"3.9975 / 10 credits"), "{texts:?}");

    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let codex = bounds(&app, "id:usage-card-codex");
    let command_code = bounds(&app, "id:usage-card-commandcode");
    let dsh = bounds(&app, "id:usage-card-dsh");
    let assert_provider_rows = |rows: [Bounds<Points>; 3]| {
        for pair in rows.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(a.size.height.0 > 0.0 && b.size.height.0 > 0.0);
            assert!(
                b.origin.y.0 >= a.origin.y.0 + a.size.height.0 - 1.0,
                "provider groups stack without overlapping: {a:?} {b:?}"
            );
            assert!(
                (a.origin.x.0 - b.origin.x.0).abs() <= 1.0
                    && (a.size.width.0 - b.size.width.0).abs() <= 1.0,
                "provider groups share the same table edges: {a:?} {b:?}"
            );
        }
    };
    app.wait_for("id:usage-table").unwrap();
    assert_provider_rows([codex, command_code, dsh]);
    app.wait_for("id:sidebar >> text:Command Code").unwrap();
    app.type_text("id:sidebar-search", "command").unwrap();
    app.wait_for("id:sidebar >> text:1 result").unwrap();
    assert!(!app.screen().matches("id:sidebar >> text:Codex").unwrap());
    app.press("id:sidebar-usage-commandcode").unwrap();
    assert!(
        app.screen()
            .selected("id:sidebar-usage-commandcode")
            .unwrap()
    );
    app.wait_for("id:usage-card-commandcode").unwrap();
    assert!(!app.screen().matches("id:usage-card-codex").unwrap());
    app.press("id:sidebar-search-clear").unwrap();
    app.press("id:sidebar-usage-all").unwrap();
    app.wait_for("id:usage-card-codex").unwrap();
    assert!(
        (codex.size.width.0 - 792.0).abs() <= 2.0,
        "bounded table: {codex:?}"
    );

    server.set_credits(Reply::Ok(credits_fixture(2.5)));
    server.set_credits_delay(Duration::from_millis(300));
    let baseline_requests = server.requests().len();
    app.press("id:usage-card-refresh-commandcode").unwrap();
    app.wait_until(
        "Command Code refresh starts",
        Duration::from_secs(2),
        |screen| {
            !screen
                .enabled("id:usage-card-refresh-commandcode")
                .unwrap_or(true)
        },
    )
    .unwrap();
    let texts = app.screen().texts();
    assert!(
        texts
            .iter()
            .all(|text| !text.contains("Refreshing") && !text.contains("正在刷新")),
        "refreshing is shown by the spinner, not a text label: {texts:?}"
    );
    assert!(
        !app.screen()
            .enabled("id:usage-card-refresh-commandcode")
            .unwrap(),
        "refreshing card disables its own button"
    );
    assert!(app.screen().enabled("id:usage-card-refresh-codex").unwrap());
    assert!(app.screen().enabled("id:usage-card-refresh-dsh").unwrap());
    assert!(
        !app.screen().enabled("id:usage-refresh").unwrap(),
        "global refresh is disabled while any card refreshes"
    );

    app.wait_for("2.5 / 10 credits").unwrap();
    assert!(
        app.screen()
            .enabled("id:usage-card-refresh-commandcode")
            .unwrap()
    );
    assert!(app.screen().enabled("id:usage-refresh").unwrap());
    let requests = server.requests();
    let refreshed_requests = &requests[baseline_requests..];
    assert!(
        refreshed_requests
            .iter()
            .any(|path| path.ends_with("/alpha/billing/credits")),
        "{refreshed_requests:?}"
    );
    assert!(
        refreshed_requests.iter().all(|path| {
            path.ends_with("/alpha/billing/credits")
                || path.ends_with("/alpha/billing/subscriptions")
        }),
        "single-card refresh must not fetch other providers: {refreshed_requests:?}"
    );

    app.press("id:usage-open").unwrap();
    app.wait_for_gone("id:usage-window", Duration::from_secs(2))
        .unwrap();
    let before_reopen = server.requests().len();
    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    let requests_for_wait = Arc::clone(&server.requests);
    let reopened_fetch = app.wait_until(
        "opening usage should not trigger a refresh",
        Duration::from_millis(400),
        move |_| requests_for_wait.lock().unwrap().len() > before_reopen,
    );
    assert!(
        reopened_fetch.is_err(),
        "opening the usage page must not request usage: {:?}",
        &server.requests()[before_reopen..]
    );

    app.set_viewport(Size {
        width: px(1600.0),
        height: px(900.0),
    })
    .unwrap();
    app.wait_for("id:usage-card-dsh").unwrap();
    let codex_wide = bounds(&app, "id:usage-card-codex");
    let command_wide = bounds(&app, "id:usage-card-commandcode");
    let dsh_wide = bounds(&app, "id:usage-card-dsh");
    assert_provider_rows([codex_wide, command_wide, dsh_wide]);
    assert!(
        (codex_wide.size.width.0 - codex.size.width.0).abs() <= 1.0,
        "resizing beyond the reading width should increase margins, not stretch the table"
    );
    assert!(codex_wide.origin.x.0 > codex.origin.x.0);
    app.set_viewport(Size {
        width: px(880.0),
        height: px(640.0),
    })
    .unwrap();
    let narrow = bounds(&app, "id:usage-card-codex");
    assert_provider_rows([
        narrow,
        bounds(&app, "id:usage-card-commandcode"),
        bounds(&app, "id:usage-card-dsh"),
    ]);
    assert!(narrow.size.width.0 < 640.0);
    // New data must not move the scrolled page.
    app.scroll("id:usage-content", px(120.0)).unwrap();
    let scrolled = bounds(&app, "id:usage-card-codex");
    assert!(
        scrolled.origin.y < narrow.origin.y,
        "{scrolled:?} {narrow:?}"
    );
    server.set_credits(Reply::Ok(credits_fixture(4.0)));
    app.press("id:usage-card-refresh-commandcode").unwrap();
    app.wait_for("4 / 10 credits").unwrap();
    assert_eq!(bounds(&app, "id:usage-card-codex"), scrolled);
    app.scroll("id:usage-content", px(-120.0)).unwrap();

    let first_row = bounds(&app, "id:usage-window-codex-five_hour");
    let second_row = bounds(&app, "id:usage-window-codex-weekly");
    assert!(
        first_row.size.height.0 <= 80.0,
        "narrow usage rows stay compact: {first_row:?}"
    );
    assert!(
        (second_row.origin.y.0 - (first_row.origin.y.0 + first_row.size.height.0)).abs() <= 1.0,
        "narrow usage rows stack directly: {first_row:?} {second_row:?}"
    );
    assert!(
        app.screen().texts().contains(&"12%"),
        "narrow usage rows keep showing their usage values"
    );
    let refresh = bounds(&app, "id:usage-card-refresh-codex");
    assert!(
        refresh.origin.x.0 + refresh.size.width.0 <= narrow.origin.x.0 + narrow.size.width.0 + 1.0
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn usage_provider_selection_follows_enabled_agents_and_filters_cards() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("usage-filter");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let dir = temp_dir("usage-filter-fixture");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let auth = write_auth(&dir);
    let dsh_credentials = write_dsh_credentials(&dir);
    let codex_auth = write_codex_auth(&dir);
    let server = MockServer::new(Reply::Ok(credits_fixture(3.9974811513)));
    let _env = EnvCleanup;
    // SAFETY: tests hold ENV_LOCK.
    unsafe {
        std::env::set_var("NSH_PENO_COMMANDCODE_API", &server.base);
        std::env::set_var("NSH_PENO_COMMANDCODE_AUTH", &auth);
        std::env::set_var("NSH_PENO_DEEPSEEK_API", &server.base);
        std::env::set_var("NSH_PENO_DSH_CREDENTIALS", &dsh_credentials);
        std::env::set_var("NSH_PENO_CODEX_API", &server.base);
        std::env::set_var("NSH_PENO_CODEX_AUTH", &codex_auth);
    }

    // Disabling an agent removes its usage by default, without touching the popover.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.press("id:agent-toggle-dsh").unwrap();
    app.wait_for("Disabled").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", Duration::from_secs(2))
        .unwrap();

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    app.wait_until(
        "usage refresh is ready after startup fetch",
        Duration::from_secs(10),
        |screen| screen.enabled("id:usage-refresh").unwrap_or(false),
    )
    .unwrap();
    let baseline = server.requests().len();
    app.press("id:usage-refresh").unwrap();
    app.wait_for("id:usage-card-commandcode").unwrap();
    app.wait_for("id:usage-card-codex").unwrap();
    app.wait_for("id:usage-window-commandcode-credits").unwrap();
    assert!(
        app.screen()
            .accessibility(Some("id:usage-card-dsh"))
            .unwrap()
            .is_none(),
        "a disabled agent's usage card should be hidden by default"
    );
    let requests = server.requests();
    let refreshed_requests = &requests[baseline..];
    assert!(
        refreshed_requests
            .iter()
            .all(|path| !path.ends_with("/user/balance")),
        "a disabled agent's provider must not be requested: {refreshed_requests:?}"
    );

    app.press("id:usage-providers").unwrap();
    app.wait_for("id:usage-providers-panel").unwrap();
    app.wait_for("7/8").unwrap();

    app.press("id:usage-provider-toggle-codex").unwrap();
    app.wait_for_gone("id:usage-card-codex", Duration::from_secs(3))
        .unwrap();
    app.wait_for("6/8").unwrap();

    for (provider, remaining) in [
        ("claude", "5/8"),
        ("qoder", "4/8"),
        ("codebuddy", "3/8"),
        ("antigravity", "2/8"),
        ("commandcode", "1/8"),
        ("opencode", "0/8"),
    ] {
        app.press(&format!("id:usage-provider-toggle-{provider}"))
            .unwrap();
        app.wait_for(remaining).unwrap();
    }

    app.press_key("escape").unwrap();
    app.wait_for_gone("id:usage-providers-panel", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:usage-empty-choose").unwrap();
    app.wait_for("No agents are selected for usage.").unwrap();

    app.press("id:usage-empty-choose").unwrap();
    app.wait_for("id:usage-providers-panel").unwrap();
    let before_dsh = server.requests().len();
    app.press("id:usage-provider-toggle-dsh").unwrap();
    app.wait_for("id:usage-card-dsh").unwrap();
    app.wait_for("id:usage-window-dsh-balance_cny").unwrap();
    let requests = server.requests();
    assert!(
        requests[before_dsh..]
            .iter()
            .any(|path| path.ends_with("/user/balance")),
        "explicitly enabling a provider should request it: {:?}",
        &requests[before_dsh..]
    );
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:usage-providers-panel", Duration::from_secs(2))
        .unwrap();

    let _ = std::fs::remove_dir_all(dir);
}
