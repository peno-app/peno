//! Provider usage and quota snapshots.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;

/// How often quotas are refreshed in the background.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Hard upper bound for one background refresh batch to report back before its
/// remaining `loading` cards are marked `timeout` and the slot is released.
/// Individual HTTP and CLI timeouts are 15s (18s worst case with keychain reads),
/// so a batch that exceeds this is considered stuck.
pub const REFRESH_TIMEOUT: Duration = Duration::from_secs(20);

pub const FIVE_HOUR_WINDOW: &str = "five_hour";
pub const WEEKLY_WINDOW: &str = "weekly";
pub const MONTHLY_WINDOW: &str = "monthly";
pub const CREDITS_WINDOW: &str = "credits";
pub const ADD_ON_CREDITS_WINDOW: &str = "add_on_credits";
pub const EXTRA_CREDITS_WINDOW: &str = "extra_credits";
pub const TOTAL_CREDITS_WINDOW: &str = "total_credits";
pub const PREPAID_CREDITS_WINDOW: &str = "prepaid_credits";
pub const SHARED_CREDITS_WINDOW: &str = "shared_credits";

/// Providers that can read subscription usage or balance from a local sign-in.
pub const SUPPORTED_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
    ProviderKind::Antigravity,
    ProviderKind::CommandCode,
    ProviderKind::OpenCode,
    ProviderKind::Dsh,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaStatus {
    #[default]
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Used share of the window, 0..=100.
    pub used_percent: Option<f64>,
    pub used: Option<f64>,
    pub limit: Option<f64>,
    pub remaining: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    pub resets_at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum QuotaError {
    NotSignedIn,
    Unauthorized,
    NoSubscription,
    UnsupportedPlan { plan_id: String },
    RateLimited { retry_after_ms: Option<u64> },
    Http { status: u16 },
    Timeout,
    Network,
    InvalidResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuota {
    pub provider: ProviderKind,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub status: QuotaStatus,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub error: Option<QuotaError>,
    #[serde(default)]
    pub updated_at_ms: Option<u64>,
    #[serde(default)]
    pub retry_after_ms: Option<u64>,
}

impl ProviderQuota {
    pub fn loading(provider: ProviderKind) -> Self {
        Self {
            provider,
            account: None,
            plan: None,
            status: QuotaStatus::Loading,
            windows: Vec::new(),
            error: None,
            updated_at_ms: None,
            retry_after_ms: None,
        }
    }

    pub fn error(provider: ProviderKind, error: QuotaError) -> Self {
        let retry_after_ms = match &error {
            QuotaError::RateLimited { retry_after_ms } => *retry_after_ms,
            _ => None,
        };
        Self {
            provider,
            account: None,
            plan: None,
            status: QuotaStatus::Error,
            windows: Vec::new(),
            error: Some(error),
            updated_at_ms: None,
            retry_after_ms,
        }
    }
}

pub fn fetch_all() -> Vec<ProviderQuota> {
    fetch_providers(SUPPORTED_PROVIDERS, None)
}

pub fn fetch_providers(
    providers: &[ProviderKind],
    proxy: Option<&ProxyConfig>,
) -> Vec<ProviderQuota> {
    fetch_reporting(providers, proxy, |_| {})
}

/// Adapters signal a usable local sign-in before network I/O. Only the provider
/// ID crosses the worker boundary, never credentials or a required display name.
pub(crate) fn fetch_reporting(
    providers: &[ProviderKind],
    proxy: Option<&ProxyConfig>,
    configured: impl Fn(ProviderKind) + Sync,
) -> Vec<ProviderQuota> {
    let configured = &configured;
    std::thread::scope(|scope| {
        let handles: Vec<_> = providers
            .iter()
            .copied()
            .map(|provider| {
                (
                    provider,
                    scope.spawn(move || fetch_provider(provider, proxy, || configured(provider))),
                )
            })
            .collect();
        handles
            .into_iter()
            .map(|(provider, handle)| {
                handle
                    .join()
                    .unwrap_or_else(|_| ProviderQuota::error(provider, QuotaError::Network))
            })
            .collect()
    })
}

fn fetch_provider(
    provider: ProviderKind,
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    use crate::agent::*;
    match provider {
        ProviderKind::Claude => claude::quota::fetch_reporting(proxy, configured),
        ProviderKind::Codex => codex::quota::fetch_reporting(proxy, configured),
        ProviderKind::Qoder => qoder::quota::fetch_reporting(proxy, configured),
        ProviderKind::CodeBuddy => codebuddy::quota::fetch_reporting(proxy, configured),
        ProviderKind::Antigravity => antigravity::quota::fetch_reporting(proxy, configured),
        ProviderKind::CommandCode => commandcode::quota::fetch_reporting(proxy, configured),
        ProviderKind::OpenCode => opencode::quota::fetch_reporting(proxy, configured),
        ProviderKind::Dsh => dsh::quota::fetch_reporting(proxy, configured),
        ProviderKind::Pi | ProviderKind::Fx => {
            ProviderQuota::error(provider, QuotaError::NotSignedIn)
        }
    }
}

pub(crate) const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn env_path(name: &str) -> Option<PathBuf> {
    crate::env_overrides::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn env_string(name: &str) -> Option<String> {
    crate::env_overrides::var(name)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    env_path("NSH_PENO_HOME")
        .or_else(|| env_path("HOME"))
        .or_else(|| env_path("USERPROFILE"))
}

pub(crate) fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn percent(used: f64, total: f64) -> f64 {
    if total > 0.0 {
        (100.0 * used / total).clamp(0.0, 100.0)
    } else {
        0.0
    }
}

pub(crate) fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

pub(crate) fn timestamp_ms(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(text) = value.as_str() {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Ok(datetime) = chrono::DateTime::parse_from_rfc3339(text) {
            let millis = datetime.timestamp_millis();
            return (millis > 0).then_some(millis as u64);
        }
        return text.parse::<f64>().ok().and_then(timestamp_from_number);
    }
    value.as_f64().and_then(timestamp_from_number)
}

pub(crate) fn timestamp_from_number(value: f64) -> Option<u64> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let millis = if value < 1e12 { value * 1000.0 } else { value };
    Some(millis.trunc() as u64)
}

pub(crate) fn http_agent(proxy: Option<&ProxyConfig>, url: &str) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(HTTP_TIMEOUT));
    if let Some(proxy) = proxy.filter(|proxy| !proxy.bypasses_url(url))
        && let Ok(parsed) = proxy.ureq_proxy()
    {
        builder = builder.proxy(Some(parsed));
    }
    builder.build().into()
}

pub(crate) fn map_ureq_error(error: ureq::Error) -> QuotaError {
    match error {
        ureq::Error::Timeout(_) => QuotaError::Timeout,
        ureq::Error::Io(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            QuotaError::Timeout
        }
        _ => QuotaError::Network,
    }
}

pub(crate) fn retry_after_ms(headers: &ureq::http::HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|seconds| seconds.saturating_mul(1000))
}

pub(crate) fn request_json(
    method: &str,
    url: &str,
    headers: &[(&str, String)],
    body: Option<&str>,
    proxy: Option<&ProxyConfig>,
) -> Result<Value, QuotaError> {
    let agent = http_agent(proxy, url);
    let response = if method.eq_ignore_ascii_case("POST") {
        let mut builder = agent.post(url).header("Accept", "application/json");
        for (name, value) in headers {
            builder = builder.header(*name, value.as_str());
        }
        builder
            .header("Content-Type", "application/json")
            .send(body.unwrap_or("{}"))
    } else {
        let mut builder = agent.get(url).header("Accept", "application/json");
        for (name, value) in headers {
            builder = builder.header(*name, value.as_str());
        }
        builder.call()
    };
    let mut response = response.map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(QuotaError::Unauthorized);
    }
    if status == 429 {
        return Err(QuotaError::RateLimited {
            retry_after_ms: retry_after_ms(response.headers()),
        });
    }
    if !(200..300).contains(&status) {
        return Err(QuotaError::Http { status });
    }
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(map_ureq_error)?;
    serde_json::from_str(&body).map_err(|_| QuotaError::InvalidResponse)
}

pub(crate) struct ProcessOutput {
    #[cfg(target_os = "macos")]
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub not_found: bool,
    pub failed: bool,
}

#[cfg(target_os = "macos")]
pub(crate) fn run_process(program: &str, args: &[&str], timeout: Duration) -> ProcessOutput {
    run_process_with_env(program, args, timeout, &[])
}

pub(crate) fn run_process_with_env(
    program: &str,
    args: &[&str],
    timeout: Duration,
    env: &[(String, String)],
) -> ProcessOutput {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let (mut child, tree) = match crate::process_tree::spawn(
        Command::new(program)
            .args(args)
            .envs(crate::env_overrides::snapshot())
            .envs(
                env.iter()
                    .map(|(key, value)| (key.as_str(), value.as_str())),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    ) {
        Ok(pair) => pair,
        Err(error) => {
            return ProcessOutput {
                #[cfg(target_os = "macos")]
                code: None,
                stdout: String::new(),
                stderr: String::new(),
                timed_out: false,
                not_found: error.kind() == std::io::ErrorKind::NotFound,
                failed: true,
            };
        }
    };
    let stdout = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    });
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    });
    let started = std::time::Instant::now();
    let mut status = None;
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    status = child.wait().ok();
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                break;
            }
        }
    }
    tree.finish();
    let stdout = stdout
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    ProcessOutput {
        #[cfg(target_os = "macos")]
        code: status.and_then(|exit| exit.code()),
        stdout,
        stderr,
        timed_out,
        not_found: false,
        failed: status.is_none(),
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use serde_json::Value;

    #[derive(Debug, Clone)]
    pub(crate) struct RecordedRequest {
        pub path: String,
        pub headers: HashMap<String, String>,
        pub body: String,
    }

    pub(crate) struct MockResponse {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: Value,
    }

    impl MockResponse {
        pub(crate) fn ok(body: Value) -> Self {
            Self {
                status: 200,
                headers: Vec::new(),
                body,
            }
        }

        pub(crate) fn status(status: u16, body: Value) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body,
            }
        }

        pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
            self.headers.push((name.to_owned(), value.to_owned()));
            self
        }
    }

    fn read_head(stream: &mut std::net::TcpStream) -> Option<Vec<u8>> {
        let mut raw = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            if raw.windows(4).any(|window| window == b"\r\n\r\n") {
                return Some(raw);
            }
            match stream.read(&mut buffer) {
                Ok(0) => return None,
                Ok(read) => raw.extend_from_slice(&buffer[..read]),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
    }

    pub(crate) struct MockServer {
        pub base: String,
        recorded: Arc<Mutex<Vec<RecordedRequest>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl MockServer {
        pub(crate) fn spawn(
            responder: impl Fn(&RecordedRequest) -> MockResponse + Send + Sync + 'static,
        ) -> Self {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let recorded = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let responder = Arc::new(responder);
            let server_recorded = Arc::clone(&recorded);
            let server_stop = Arc::clone(&stop);
            let handle = std::thread::spawn(move || {
                let mut workers = Vec::new();
                while !server_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let responder = Arc::clone(&responder);
                            let recorded = Arc::clone(&server_recorded);
                            workers.push(std::thread::spawn(move || {
                                let _ = stream.set_nonblocking(false);
                                let Some(mut raw) = read_head(&mut stream) else {
                                    return;
                                };
                                if raw.starts_with(b"CONNECT ") {
                                    let line = String::from_utf8_lossy(&raw);
                                    let target = line
                                        .lines()
                                        .next()
                                        .and_then(|line| line.split_whitespace().nth(1))
                                        .unwrap_or("")
                                        .to_owned();
                                    recorded.lock().unwrap().push(RecordedRequest {
                                        path: format!("CONNECT {target}"),
                                        headers: HashMap::new(),
                                        body: String::new(),
                                    });
                                    let _ = stream.write_all(
                                        b"HTTP/1.1 200 Connection Established\r\n\r\n",
                                    );
                                    let _ = stream.flush();
                                    let Some(inner) = read_head(&mut stream) else {
                                        return;
                                    };
                                    raw = inner;
                                }
                                let Some(header_end) = raw
                                    .windows(4)
                                    .position(|window| window == b"\r\n\r\n")
                                    .map(|index| index + 4)
                                else {
                                    return;
                                };
                                let text = String::from_utf8_lossy(&raw[..header_end]).to_string();
                                let mut lines = text.split("\r\n");
                                let path = lines
                                    .next()
                                    .and_then(|line| line.split_whitespace().nth(1))
                                    .unwrap_or("")
                                    .to_owned();
                                let mut headers = HashMap::new();
                                for line in lines {
                                    let Some((name, value)) = line.split_once(':') else {
                                        continue;
                                    };
                                    headers.insert(
                                        name.trim().to_ascii_lowercase(),
                                        value.trim().to_owned(),
                                    );
                                }
                                let content_length = headers
                                    .get("content-length")
                                    .and_then(|value| value.parse::<usize>().ok())
                                    .unwrap_or(0);
                                let mut buffer = [0u8; 4096];
                                while raw.len() < header_end + content_length {
                                    match stream.read(&mut buffer) {
                                        Ok(0) => break,
                                        Ok(read) => raw.extend_from_slice(&buffer[..read]),
                                        Err(error)
                                            if error.kind()
                                                == std::io::ErrorKind::Interrupted =>
                                        {
                                            continue;
                                        }
                                        Err(_) => break,
                                    }
                                }
                                let body = String::from_utf8_lossy(
                                    &raw[header_end..(header_end + content_length).min(raw.len())],
                                )
                                .to_string();
                                let request = RecordedRequest {
                                    path,
                                    headers,
                                    body,
                                };
                                recorded.lock().unwrap().push(request.clone());
                                let response = responder(&request);
                                let body = response.body.to_string();
                                let mut head = format!(
                                    "HTTP/1.1 {} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                                    response.status,
                                    body.len()
                                );
                                for (name, value) in response.headers {
                                    head.push_str(&format!("{name}: {value}\r\n"));
                                }
                                head.push_str("\r\n");
                                let _ = stream.write_all(head.as_bytes());
                                let _ = stream.write_all(body.as_bytes());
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
                recorded,
                stop,
                handle: Some(handle),
            }
        }

        pub(crate) fn requests(&self) -> Vec<RecordedRequest> {
            self.recorded.lock().unwrap().clone()
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }
}
