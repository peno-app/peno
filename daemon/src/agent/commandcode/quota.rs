//! Read Command Code subscription usage from the CLI's local sign-in.
//!
//! The CLI stores its API key in `~/.commandcode/auth.json`; billing reads
//! never modify that file or the account.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    CREDITS_WINDOW, FIVE_HOUR_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    WEEKLY_WINDOW,
};

const DEFAULT_API_BASE: &str = "https://api.commandcode.ai";
const CLI_VERSION: &str = "1.100.3";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Command Code's plan ids by prefix, with the credits each grants a month and
/// whether those credits are usage-value units rather than dollars.
const PLANS: &[(&str, &str, f64, bool)] = &[
    ("individual-provider", "Provider", 0.0, false),
    ("individual-pro-v1", "Pro", 80.0, true),
    ("individual-goat", "GOAT", 70.0, true),
    ("individual-ultra", "Ultra", 300.0, false),
    ("individual-max", "Max", 150.0, false),
    ("individual-pro", "Pro", 30.0, true),
    ("individual-go", "Go", 10.0, true),
    ("teams-pro", "Teams Pro", 40.0, false),
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    name: &'static str,
    monthly: f64,
    units: bool,
}

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let Some(auth_path) = auth_path() else {
        return ProviderQuota::error(ProviderKind::CommandCode, QuotaError::NotSignedIn);
    };
    fetch_from_with_proxy(&api_base(), &auth_path, now_ms(), proxy, configured)
}

#[cfg(test)]
pub(crate) fn fetch_from(api_base: &str, auth_path: &Path, now_ms: u64) -> ProviderQuota {
    fetch_from_with_proxy(api_base, auth_path, now_ms, None, || {})
}

fn fetch_from_with_proxy(
    api_base: &str,
    auth_path: &Path,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let (api_key, account) = match read_auth(auth_path) {
        Ok(auth) => auth,
        Err(error) => return ProviderQuota::error(ProviderKind::CommandCode, error),
    };
    configured();
    let base = api_base.trim_end_matches('/');
    let credits_url = format!("{base}/alpha/billing/credits");
    let subscriptions_url = format!("{base}/alpha/billing/subscriptions");
    let agent = http_agent(proxy, base);
    let (subscription, credits) = std::thread::scope(|scope| {
        let subscriptions = scope.spawn(|| fetch_json(&agent, &subscriptions_url, &api_key));
        let credits = fetch_json(&agent, &credits_url, &api_key);
        let subscription = subscriptions.join().unwrap_or(Err(QuotaError::Network));
        (subscription, credits)
    });
    let credits = match credits {
        Ok(value) => value,
        Err(error) => return error_quota(account, error),
    };
    let subscription = match subscription {
        Ok(value) => value,
        Err(error) => {
            if credit_plan_id(&credits).is_some() {
                Value::Null
            } else {
                return error_quota(account, error);
            }
        }
    };
    match parse_quota(&credits, &subscription, account.clone(), now_ms) {
        Ok(quota) => quota,
        Err(error) => error_quota(account, error),
    }
}

pub(crate) fn parse_quota(
    credits: &Value,
    subscription: &Value,
    account: Option<String>,
    now_ms: u64,
) -> Result<ProviderQuota, QuotaError> {
    let credits_obj = credits
        .get("credits")
        .and_then(Value::as_object)
        .ok_or(QuotaError::InvalidResponse)?;
    let monthly_credits = number(credits_obj.get("monthlyCredits"));
    if monthly_credits.is_none()
        && number(credits_obj.get("purchasedCredits")).is_none()
        && number(credits_obj.get("freeCredits")).is_none()
    {
        return Err(QuotaError::InvalidResponse);
    }
    let purchased_credits = number(credits_obj.get("purchasedCredits"))
        .unwrap_or(0.0)
        .max(0.0);
    let free_credits = number(credits_obj.get("freeCredits"))
        .unwrap_or(0.0)
        .max(0.0);
    let credits_plan_id = credits_obj
        .get("planId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let subscription = match parse_subscription(subscription)? {
        SubscriptionState::Unknown => None,
        SubscriptionState::None => return Err(QuotaError::NoSubscription),
        SubscriptionState::Active(info) => Some(info),
    };
    let plan_id = credits_plan_id
        .map(str::to_owned)
        .or_else(|| subscription.as_ref().map(|info| info.plan_id.clone()));
    let Some(plan_id) = plan_id else {
        return Err(QuotaError::InvalidResponse);
    };
    let Some(plan) = plan_for(&plan_id) else {
        return Err(QuotaError::UnsupportedPlan { plan_id });
    };

    let window_limits = credits.get("windowLimits").and_then(Value::as_object);
    let mut windows = Vec::new();
    if let Some(window) = parse_window(
        window_limits.and_then(|limits| limits.get("fiveHour")),
        FIVE_HOUR_WINDOW,
    ) {
        windows.push(window);
    }
    let weekly = parse_window(
        window_limits.and_then(|limits| limits.get("weekly")),
        WEEKLY_WINDOW,
    );
    let resets_at_ms = subscription
        .as_ref()
        .and_then(|info| info.current_period_end_ms)
        .filter(|reset| *reset > now_ms);
    if let Some(window) = weekly {
        windows.push(window);
    }
    if let Some(monthly_credits) = monthly_credits
        && plan.monthly > 0.0
    {
        let window = if plan.units {
            let pool = plan.monthly.max(monthly_credits);
            let spent = (pool - monthly_credits).max(0.0);
            QuotaWindow {
                id: CREDITS_WINDOW.to_owned(),
                label: None,
                used_percent: Some(percent(spent, pool)),
                used: Some(spent),
                limit: Some(pool),
                remaining: Some(monthly_credits),
                unit: Some("credits".to_owned()),
                resets_at_ms,
            }
        } else {
            let extra = purchased_credits + free_credits;
            let pool = plan.monthly.max(monthly_credits) + extra;
            let remaining = monthly_credits + extra;
            let spent = (pool - remaining).max(0.0);
            QuotaWindow {
                id: CREDITS_WINDOW.to_owned(),
                label: None,
                used_percent: Some(percent(spent, pool)),
                used: Some(spent),
                limit: Some(pool),
                remaining: Some(remaining),
                unit: Some("usd".to_owned()),
                resets_at_ms,
            }
        };
        windows.push(window);
    }
    Ok(ProviderQuota {
        provider: ProviderKind::CommandCode,
        account,
        plan: Some(plan.name.to_owned()),
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

struct SubscriptionInfo {
    plan_id: String,
    current_period_end_ms: Option<u64>,
}

enum SubscriptionState {
    Unknown,
    None,
    Active(SubscriptionInfo),
}

fn parse_subscription(value: &Value) -> Result<SubscriptionState, QuotaError> {
    if value.is_null() {
        return Ok(SubscriptionState::Unknown);
    }
    let object = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    if object.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(QuotaError::InvalidResponse);
    }
    let Some(data) = object.get("data").and_then(Value::as_object) else {
        return Ok(SubscriptionState::None);
    };
    let plan_id = data
        .get("planId")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let status = data.get("status").and_then(Value::as_str).unwrap_or("");
    if plan_id.is_empty() || matches!(status, "canceled" | "incomplete_expired") {
        return Ok(SubscriptionState::None);
    }
    Ok(SubscriptionState::Active(SubscriptionInfo {
        plan_id: plan_id.to_owned(),
        current_period_end_ms: timestamp_ms(data.get("currentPeriodEnd")),
    }))
}

fn plan_for(id: &str) -> Option<Plan> {
    let normalized = id.trim().to_ascii_lowercase().replace('_', "-");
    PLANS
        .iter()
        .filter(|(prefix, ..)| normalized.starts_with(prefix))
        .max_by_key(|(prefix, ..)| prefix.len())
        .map(|(_, name, monthly, units)| Plan {
            name,
            monthly: *monthly,
            units: *units,
        })
}

fn parse_window(value: Option<&Value>, id: &str) -> Option<QuotaWindow> {
    let window = value?.as_object()?;
    let used = number(window.get("used"))?;
    let cap = number(window.get("cap"))?;
    if cap <= 0.0 {
        return None;
    }
    let used = used.max(0.0);
    Some(QuotaWindow {
        id: id.to_owned(),
        label: None,
        used_percent: Some(percent(used, cap)),
        used: Some(used),
        limit: Some(cap),
        remaining: Some((cap - used).max(0.0)),
        unit: None,
        resets_at_ms: timestamp_ms(window.get("resetAt")),
    })
}

fn percent(used: f64, total: f64) -> f64 {
    if total > 0.0 {
        (100.0 * used / total).clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

fn timestamp_ms(value: Option<&Value>) -> Option<u64> {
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

fn timestamp_from_number(value: f64) -> Option<u64> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let millis = if value < 1e12 { value * 1000.0 } else { value };
    Some(millis.trunc() as u64)
}

fn credit_plan_id(credits: &Value) -> Option<&str> {
    credits
        .get("credits")?
        .get("planId")?
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

fn read_auth(path: &Path) -> Result<(String, Option<String>), QuotaError> {
    let text = fs::read_to_string(path).map_err(|_| QuotaError::NotSignedIn)?;
    let value: Value = serde_json::from_str(&text).map_err(|_| QuotaError::NotSignedIn)?;
    let api_key = value
        .get("apiKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .ok_or(QuotaError::NotSignedIn)?;
    let account = value
        .get("userName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    Ok((api_key.to_owned(), account))
}

fn http_agent(proxy: Option<&ProxyConfig>, url: &str) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(REQUEST_TIMEOUT));
    if let Some(proxy) = proxy.filter(|proxy| !proxy.bypasses_url(url))
        && let Ok(parsed) = proxy.ureq_proxy()
    {
        builder = builder.proxy(Some(parsed));
    }
    builder.build().into()
}

fn fetch_json(agent: &ureq::Agent, url: &str, api_key: &str) -> Result<Value, QuotaError> {
    let mut response = agent
        .get(url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .header("User-Agent", "cli")
        .header("x-command-code-version", CLI_VERSION)
        .header("x-cli-environment", "production")
        .header("x-cli-surface", "cli")
        .header("x-taste-learning", "false")
        .call()
        .map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(QuotaError::Unauthorized);
    }
    if status == 429 {
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(|seconds| seconds.saturating_mul(1000));
        return Err(QuotaError::RateLimited { retry_after_ms });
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

fn map_ureq_error(error: ureq::Error) -> QuotaError {
    match error {
        ureq::Error::Timeout(_) => QuotaError::Timeout,
        ureq::Error::Io(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            QuotaError::Timeout
        }
        _ => QuotaError::Network,
    }
}

fn error_quota(account: Option<String>, error: QuotaError) -> ProviderQuota {
    let mut quota = ProviderQuota::error(ProviderKind::CommandCode, error);
    quota.account = account;
    quota
}

fn auth_path() -> Option<PathBuf> {
    if let Some(path) = env_path("NSH_PENO_COMMANDCODE_AUTH") {
        return Some(path);
    }
    let home = env_path("NSH_PENO_HOME")
        .or_else(|| env_path("HOME"))
        .or_else(|| env_path("USERPROFILE"))?;
    Some(home.join(".commandcode").join("auth.json"))
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn api_base() -> String {
    std::env::var("NSH_PENO_COMMANDCODE_API")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_API_BASE.to_owned())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use serde_json::json;

    use super::*;
    use crate::quota::{FIVE_HOUR_WINDOW, QuotaError, QuotaStatus, WEEKLY_WINDOW};

    const NOW: u64 = 1_795_000_000_000;

    fn credits_fixture() -> Value {
        json!({
            "credits": {
                "belowThreshold": false,
                "creditThreshold": 1,
                "monthlyCredits": 3.9974811513,
                "purchasedCredits": 0,
                "freeCredits": 0
            },
            "moat": null,
            "sandboxAccess": false,
            "sandboxMinutes": 0,
            "windowLimits": {
                "limited": true,
                "exceeded": false,
                "fiveHour": {
                    "used": 0,
                    "cap": 3,
                    "exceeded": false,
                    "resetAt": 0
                },
                "weekly": {
                    "used": 0.7286854214,
                    "cap": 6,
                    "exceeded": false,
                    "resetAt": 1798633535292u64
                }
            }
        })
    }

    fn subscription_fixture() -> Value {
        json!({
            "success": true,
            "data": {
                "id": "sub_test",
                "status": "active",
                "planId": "individual-go-v1",
                "currentPeriodStart": "2026-12-09T08:13:57.000Z",
                "currentPeriodEnd": "2027-01-09T08:13:57.000Z",
                "cancelAtPeriodEnd": true
            }
        })
    }

    fn temp_auth(tag: &str, api_key: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "peno-commandcode-quota-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".commandcode")).unwrap();
        let path = dir.join(".commandcode/auth.json");
        std::fs::write(
            &path,
            json!({
                "apiKey": api_key,
                "authenticatedAt": "2026-12-01T00:00:00.000Z",
                "keyName": "test",
                "userId": "user_test",
                "userName": "Test User"
            })
            .to_string(),
        )
        .unwrap();
        path
    }

    #[derive(Debug, Clone)]
    struct RecordedRequest {
        path: String,
        headers: HashMap<String, String>,
    }

    struct MockResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: Value,
    }

    impl MockResponse {
        fn ok(body: Value) -> Self {
            Self {
                status: 200,
                headers: Vec::new(),
                body,
            }
        }

        fn status(status: u16, body: Value) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body,
            }
        }
    }

    fn spawn_mock(
        responder: impl Fn(&str) -> MockResponse + Send + Sync + 'static,
    ) -> (String, Arc<Mutex<Vec<RecordedRequest>>>, JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let responder = Arc::new(responder);
        let recorded_for_server = Arc::clone(&recorded);
        let handle = std::thread::spawn(move || {
            let mut workers = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let responder = Arc::clone(&responder);
                let recorded = Arc::clone(&recorded_for_server);
                workers.push(std::thread::spawn(move || {
                    let mut raw = Vec::new();
                    let mut buffer = [0u8; 1024];
                    while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
                        let read = stream.read(&mut buffer).unwrap();
                        if read == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buffer[..read]);
                    }
                    let text = String::from_utf8_lossy(&raw);
                    let mut lines = text.split("\r\n");
                    let request_line = lines.next().unwrap_or("");
                    let path = request_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("")
                        .to_owned();
                    let mut headers = HashMap::new();
                    for line in lines {
                        let Some((name, value)) = line.split_once(':') else {
                            continue;
                        };
                        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
                    }
                    recorded.lock().unwrap().push(RecordedRequest {
                        path: path.clone(),
                        headers,
                    });
                    let response = responder(&path);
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
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(body.as_bytes()).unwrap();
                    stream.flush().unwrap();
                }));
            }
            for worker in workers {
                worker.join().unwrap();
            }
        });
        (base, recorded, handle)
    }

    #[test]
    fn parses_go_plan_windows_and_credits() {
        let quota = parse_quota(
            &credits_fixture(),
            &subscription_fixture(),
            Some("Test User".to_owned()),
            NOW,
        )
        .expect("quota");
        assert_eq!(quota.provider, ProviderKind::CommandCode);
        assert_eq!(quota.account.as_deref(), Some("Test User"));
        assert_eq!(quota.plan.as_deref(), Some("Go"));
        assert_eq!(quota.status, QuotaStatus::Ready);
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert!(quota.error.is_none());
        assert_eq!(quota.windows.len(), 3, "{:?}", quota.windows);

        let five = &quota.windows[0];
        assert_eq!(five.id, FIVE_HOUR_WINDOW);
        assert_eq!(five.used_percent, Some(0.0));
        assert_eq!(five.used, Some(0.0));
        assert_eq!(five.limit, Some(3.0));
        assert_eq!(five.remaining, Some(3.0));
        assert_eq!(five.resets_at_ms, None);

        let weekly = &quota.windows[1];
        assert_eq!(weekly.id, WEEKLY_WINDOW);
        let weekly_pct = weekly.used_percent.expect("weekly percent");
        assert!((weekly_pct - 12.144757).abs() < 0.001, "{weekly_pct}");
        assert_eq!(weekly.resets_at_ms, Some(1798633535292));

        let credits = &quota.windows[2];
        assert_eq!(credits.id, crate::quota::CREDITS_WINDOW);
        let credits_pct = credits.used_percent.expect("credits percent");
        assert!((credits_pct - 60.025188).abs() < 0.001, "{credits_pct}");
        assert_eq!(credits.limit, Some(10.0));
        assert_eq!(credits.remaining, Some(3.9974811513));
        assert!((credits.used.expect("used") - 6.0025188487).abs() < 0.000001);
        assert_eq!(credits.unit.as_deref(), Some("credits"));
        assert_eq!(credits.resets_at_ms, Some(1799482437000));
    }

    fn plan_tuple(id: &str) -> Option<(&'static str, f64, bool)> {
        plan_for(id).map(|plan| (plan.name, plan.monthly, plan.units))
    }

    #[test]
    fn matches_plan_prefixes_longest_first() {
        assert_eq!(
            plan_tuple("individual-pro-v1-monthly"),
            Some(("Pro", 80.0, true))
        );
        assert_eq!(
            plan_tuple("individual-pro-monthly"),
            Some(("Pro", 30.0, true))
        );
        assert_eq!(
            plan_tuple("individual-goat-monthly"),
            Some(("GOAT", 70.0, true))
        );
        assert_eq!(plan_tuple("individual-go-v1"), Some(("Go", 10.0, true)));
        assert_eq!(plan_tuple("individual-max"), Some(("Max", 150.0, false)));
        assert_eq!(
            plan_tuple("individual-ultra"),
            Some(("Ultra", 300.0, false))
        );
        assert_eq!(
            plan_tuple("teams-pro-2026"),
            Some(("Teams Pro", 40.0, false))
        );
        assert_eq!(
            plan_tuple("individual-provider"),
            Some(("Provider", 0.0, false))
        );
        assert_eq!(plan_tuple("individual_pro_v1"), Some(("Pro", 80.0, true)));
        assert_eq!(plan_tuple("enterprise"), None);
    }

    #[test]
    fn unknown_plan_is_reported() {
        let mut sub = subscription_fixture();
        sub["data"]["planId"] = json!("enterprise-2026");
        let error = parse_quota(&credits_fixture(), &sub, None, NOW).expect_err("error");
        assert_eq!(
            error,
            QuotaError::UnsupportedPlan {
                plan_id: "enterprise-2026".to_owned()
            }
        );
    }

    #[test]
    fn unreadable_or_missing_subscription_is_an_error() {
        let error = parse_quota(&credits_fixture(), &json!({"success": false}), None, NOW)
            .expect_err("success false");
        assert_eq!(error, QuotaError::InvalidResponse);

        let mut canceled = subscription_fixture();
        canceled["data"]["status"] = json!("canceled");
        let error = parse_quota(&credits_fixture(), &canceled, None, NOW).expect_err("canceled");
        assert_eq!(error, QuotaError::NoSubscription);
    }

    #[test]
    fn fetch_reads_auth_and_sends_command_code_headers() {
        let auth = temp_auth("fetch-ok", "test-api-key");
        let (base, recorded, server) = spawn_mock(|path| match path {
            "/alpha/billing/credits" => MockResponse::ok(credits_fixture()),
            "/alpha/billing/subscriptions" => MockResponse::ok(subscription_fixture()),
            other => MockResponse::status(404, json!({"path": other})),
        });
        let quota = fetch_from(&base, &auth, NOW);
        server.join().unwrap();
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.plan.as_deref(), Some("Go"));
        assert_eq!(quota.account.as_deref(), Some("Test User"));
        assert_eq!(quota.windows.len(), 3);

        let requests = recorded.lock().unwrap().clone();
        assert_eq!(requests.len(), 2, "{requests:?}");
        let mut paths: Vec<&str> = requests
            .iter()
            .map(|request| request.path.as_str())
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            ["/alpha/billing/credits", "/alpha/billing/subscriptions"]
        );
        for request in &requests {
            assert_eq!(
                request.headers.get("authorization").map(String::as_str),
                Some("Bearer test-api-key")
            );
            assert_eq!(
                request.headers.get("user-agent").map(String::as_str),
                Some("cli")
            );
            assert_eq!(
                request.headers.get("accept").map(String::as_str),
                Some("application/json")
            );
            assert!(
                request
                    .headers
                    .get("x-command-code-version")
                    .is_some_and(|value| !value.is_empty()),
                "{:?}",
                request.headers
            );
            assert_eq!(
                request.headers.get("x-cli-environment").map(String::as_str),
                Some("production")
            );
            assert_eq!(
                request.headers.get("x-taste-learning").map(String::as_str),
                Some("false")
            );
        }
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn fetch_without_auth_is_signed_out() {
        let dir = std::env::temp_dir().join(format!(
            "peno-commandcode-quota-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let quota = fetch_from("http://127.0.0.1:9", &dir.join("auth.json"), NOW);
        assert_eq!(quota.status, QuotaStatus::Error);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
        assert!(quota.windows.is_empty());
    }

    #[test]
    fn fetch_maps_unauthorized_and_rate_limit_responses() {
        let auth = temp_auth("fetch-errors", "test-api-key");
        let (base, _recorded, server) = spawn_mock(|path| {
            if path == "/alpha/billing/subscriptions" {
                MockResponse::ok(subscription_fixture())
            } else {
                MockResponse::status(401, json!({"error": "unauthorized"}))
            }
        });
        let quota = fetch_from(&base, &auth, NOW);
        server.join().unwrap();
        assert_eq!(quota.status, QuotaStatus::Error);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let (base, _recorded, server) = spawn_mock(|path| {
            if path == "/alpha/billing/subscriptions" {
                MockResponse::ok(subscription_fixture())
            } else {
                let mut response = MockResponse::status(429, json!({"error": "rate limited"}));
                response
                    .headers
                    .push(("Retry-After".to_owned(), "120".to_owned()));
                response
            }
        });
        let quota = fetch_from(&base, &auth, NOW);
        server.join().unwrap();
        assert_eq!(quota.status, QuotaStatus::Error);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(120_000)
            })
        );
        assert_eq!(quota.retry_after_ms, Some(120_000));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn fetch_maps_server_errors() {
        let auth = temp_auth("fetch-500", "test-api-key");
        let (base, _recorded, server) = spawn_mock(|path| {
            if path == "/alpha/billing/subscriptions" {
                MockResponse::ok(subscription_fixture())
            } else {
                MockResponse::status(503, json!({"error": "unavailable"}))
            }
        });
        let quota = fetch_from(&base, &auth, NOW);
        server.join().unwrap();
        assert_eq!(quota.status, QuotaStatus::Error);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 503 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }
}
