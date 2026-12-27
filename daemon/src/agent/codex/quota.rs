//! Read Codex (ChatGPT subscription) usage from the backend usage endpoint.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    CREDITS_WINDOW, FIVE_HOUR_WINDOW, MONTHLY_WINDOW, ProviderQuota, QuotaError, QuotaStatus,
    QuotaWindow, WEEKLY_WINDOW, env_path, home_dir, now_ms, number, percent, request_json,
    timestamp_ms,
};

const DEFAULT_API_BASE: &str = "https://chatgpt.com";
const CLIENT_VERSION: &str = "0.173.0";
const SESSION_WINDOW_SECONDS: f64 = 5.0 * 60.0 * 60.0;
const WEEKLY_WINDOW_SECONDS: f64 = 7.0 * 24.0 * 60.0 * 60.0;
const WINDOW_TOLERANCE_SECONDS: f64 = 60.0;

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let Some(auth_path) = auth_path() else {
        return ProviderQuota::error(ProviderKind::Codex, QuotaError::NotSignedIn);
    };
    fetch_reporting_from(&api_base(), &auth_path, now_ms(), proxy, configured)
}

#[cfg(test)]
pub(crate) fn fetch_from(api_base: &str, auth_path: &Path, now_ms: u64) -> ProviderQuota {
    fetch_from_with_proxy(api_base, auth_path, now_ms, None)
}

#[cfg(test)]
fn fetch_from_with_proxy(
    api_base: &str,
    auth_path: &Path,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
) -> ProviderQuota {
    fetch_reporting_from(api_base, auth_path, now_ms, proxy, || {})
}

fn fetch_reporting_from(
    api_base: &str,
    auth_path: &Path,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let (token, account_id) = match read_auth(auth_path) {
        Ok(auth) => auth,
        Err(error) => return ProviderQuota::error(ProviderKind::Codex, error),
    };
    configured();
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/backend-api/wham/usage");
    let mut headers = vec![
        ("Authorization", format!("Bearer {token}")),
        ("User-Agent", format!("codex_cli_rs/{CLIENT_VERSION}")),
        ("originator", "codex_cli_rs".to_owned()),
        ("version", CLIENT_VERSION.to_owned()),
    ];
    if let Some(account_id) = account_id.filter(|id| !id.is_empty()) {
        headers.push(("chatgpt-account-id", account_id));
    }
    let body = match request_json("GET", &url, &headers, None, proxy) {
        Ok(body) => body,
        Err(error) => return ProviderQuota::error(ProviderKind::Codex, error),
    };
    match parse_usage(&body, now_ms) {
        Ok(quota) => quota,
        Err(error) => ProviderQuota::error(ProviderKind::Codex, error),
    }
}

pub(crate) fn parse_usage(value: &Value, now_ms: u64) -> Result<ProviderQuota, QuotaError> {
    let data = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    let plan_raw = data
        .get("plan_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .ok_or(QuotaError::InvalidResponse)?;
    let plan = Some(plan_name(plan_raw));

    let primary = data
        .get("rate_limit")
        .and_then(|limit| limit.get("primary_window"));
    let secondary = data
        .get("rate_limit")
        .and_then(|limit| limit.get("secondary_window"));
    let (session, weekly) = classify_windows(primary, secondary);
    let mut windows = Vec::new();
    if let Some(window) = map_rate_window(session, FIVE_HOUR_WINDOW) {
        windows.push(window);
    }
    if let Some(window) = map_rate_window(weekly, WEEKLY_WINDOW) {
        windows.push(window);
    }
    if windows.is_empty()
        && let Some(window) = map_spend_limit(
            data.get("spend_control")
                .and_then(|control| control.get("individual_limit")),
        )
    {
        windows.push(window);
    }
    if let Some(window) = map_credits(data.get("credits")) {
        windows.push(window);
    }

    Ok(ProviderQuota {
        provider: ProviderKind::Codex,
        account: None,
        plan,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn classify_windows<'a>(
    primary: Option<&'a Value>,
    secondary: Option<&'a Value>,
) -> (Option<&'a Value>, Option<&'a Value>) {
    let mut session = None;
    let mut weekly = None;
    for window in [primary, secondary].into_iter().flatten() {
        if map_rate_window(Some(window), FIVE_HOUR_WINDOW).is_none() {
            continue;
        }
        match window_kind(window) {
            Some(FIVE_HOUR_WINDOW) if session.is_none() => session = Some(window),
            Some(WEEKLY_WINDOW) if weekly.is_none() => weekly = Some(window),
            Some(_) => {}
            None => {
                if session.is_none() {
                    session = Some(window);
                } else if weekly.is_none() {
                    weekly = Some(window);
                }
            }
        }
    }
    if session.is_none() && primary.is_some() && window_kind(primary.unwrap()).is_none() {
        session = primary;
    }
    if weekly.is_none() && secondary.is_some() && window_kind(secondary.unwrap()).is_none() {
        weekly = secondary;
    }
    (session, weekly)
}

fn window_kind(window: &Value) -> Option<&'static str> {
    let seconds = number(window.get("limit_window_seconds"))?;
    if seconds <= 0.0 {
        return None;
    }
    if (seconds - SESSION_WINDOW_SECONDS).abs() <= WINDOW_TOLERANCE_SECONDS {
        Some(FIVE_HOUR_WINDOW)
    } else if (seconds - WEEKLY_WINDOW_SECONDS).abs() <= WINDOW_TOLERANCE_SECONDS {
        Some(WEEKLY_WINDOW)
    } else {
        None
    }
}

fn map_rate_window(raw: Option<&Value>, id: &str) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    let used = number(raw.get("used_percent"))?;
    Some(QuotaWindow {
        id: id.to_owned(),
        label: None,
        used_percent: Some(used.clamp(0.0, 100.0)),
        used: None,
        limit: None,
        remaining: None,
        unit: None,
        resets_at_ms: timestamp_ms(raw.get("reset_at")),
    })
}

fn map_spend_limit(raw: Option<&Value>) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    let limit = number(raw.get("limit"))?;
    let used = number(raw.get("used"))?;
    if limit <= 0.0 || used < 0.0 {
        return None;
    }
    let unit = raw
        .get("unit")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|unit| !unit.is_empty())
        .map(|unit| {
            let lower = unit.to_ascii_lowercase();
            if lower == "credit" || lower == "credits" {
                "credits".to_owned()
            } else {
                lower
            }
        });
    Some(QuotaWindow {
        id: MONTHLY_WINDOW.to_owned(),
        label: Some("Monthly spend".to_owned()),
        used_percent: Some(percent(used, limit)),
        used: Some(used),
        limit: Some(limit),
        remaining: Some((limit - used).max(0.0)),
        unit,
        resets_at_ms: timestamp_ms(raw.get("reset_at")),
    })
}

fn map_credits(raw: Option<&Value>) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    if raw.get("has_credits").and_then(Value::as_bool) != Some(true)
        || raw.get("unlimited").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let balance = number(raw.get("balance"))?;
    if balance <= 0.0 {
        return None;
    }
    Some(QuotaWindow {
        id: CREDITS_WINDOW.to_owned(),
        label: None,
        used_percent: None,
        used: None,
        limit: None,
        remaining: Some(balance),
        unit: Some("credits".to_owned()),
        resets_at_ms: None,
    })
}

fn plan_name(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    match lower.as_str() {
        "pro" => "Pro".to_owned(),
        "plus" => "Plus".to_owned(),
        "free" => "Free".to_owned(),
        "go" => "Go".to_owned(),
        "team" => "Team".to_owned(),
        "business" => "Business".to_owned(),
        "enterprise" => "Enterprise".to_owned(),
        "edu" | "education" => "Edu".to_owned(),
        "prolite" => "Pro Lite".to_owned(),
        "promax" => "Pro Max".to_owned(),
        _ => raw.to_owned(),
    }
}

fn read_auth(path: &Path) -> Result<(String, Option<String>), QuotaError> {
    let value = crate::quota::read_json(path).ok_or(QuotaError::NotSignedIn)?;
    let tokens = value.get("tokens").and_then(Value::as_object);
    let token = tokens
        .and_then(|tokens| tokens.get("access_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .ok_or(QuotaError::NotSignedIn)?;
    let account_id = tokens
        .and_then(|tokens| tokens.get("account_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Ok((token.to_owned(), account_id))
}

fn auth_path() -> Option<PathBuf> {
    if let Some(path) = env_path("NSH_PENO_CODEX_AUTH") {
        return Some(path);
    }
    if let Some(home) = env_path("CODEX_HOME") {
        return Some(home.join("auth.json"));
    }
    Some(home_dir()?.join(".codex").join("auth.json"))
}

fn api_base() -> String {
    std::env::var("NSH_PENO_CODEX_API")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_API_BASE.to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::quota::test_support::{MockResponse, MockServer};
    use crate::quota::{QuotaError, QuotaStatus};

    const NOW: u64 = 1_795_000_000_000;

    fn temp_auth(tag: &str, value: Value) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("peno-codex-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("auth.json");
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    fn usage_fixture() -> Value {
        json!({
            "plan_type": "pro",
            "rate_limit": {
                "allowed": true,
                "limit_reached": false,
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
            },
            "credits": {"has_credits": true, "unlimited": false, "balance": "12.5"}
        })
    }

    #[test]
    fn fetch_reads_chatgpt_tokens_and_parses_windows() {
        let auth = temp_auth(
            "ok",
            json!({
                "auth_mode": "chatgpt",
                "tokens": {"access_token": "codex-token", "account_id": "acct-1"}
            }),
        );
        let server = MockServer::spawn(|_| MockResponse::ok(usage_fixture()));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.plan.as_deref(), Some("Pro"));
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert_eq!(quota.windows.len(), 3, "{:?}", quota.windows);

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/backend-api/wham/usage");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer codex-token")
        );
        assert_eq!(
            requests[0]
                .headers
                .get("chatgpt-account-id")
                .map(String::as_str),
            Some("acct-1")
        );
        assert_eq!(
            requests[0].headers.get("originator").map(String::as_str),
            Some("codex_cli_rs")
        );
        assert!(
            requests[0]
                .headers
                .get("user-agent")
                .is_some_and(|value| value.starts_with("codex_cli_rs/"))
        );

        let five = &quota.windows[0];
        assert_eq!(five.id, FIVE_HOUR_WINDOW);
        assert_eq!(five.used_percent, Some(12.0));
        assert_eq!(five.resets_at_ms, Some(1_800_000_000_000));

        let weekly = &quota.windows[1];
        assert_eq!(weekly.id, WEEKLY_WINDOW);
        assert_eq!(weekly.used_percent, Some(45.0));
        assert_eq!(weekly.resets_at_ms, Some(1_800_604_800_000));

        let credits = &quota.windows[2];
        assert_eq!(credits.id, CREDITS_WINDOW);
        assert_eq!(credits.remaining, Some(12.5));
        assert_eq!(credits.unit.as_deref(), Some("credits"));
        assert_eq!(credits.used_percent, None);
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn fetch_routes_through_configured_proxy() {
        let auth = temp_auth(
            "proxy",
            json!({
                "auth_mode": "chatgpt",
                "tokens": {"access_token": "codex-token", "account_id": "acct-1"}
            }),
        );
        let proxy_server = MockServer::spawn(|_| MockResponse::ok(usage_fixture()));
        let proxy =
            crate::proxy::ProxyConfig::from_settings(&proxy_server.base, "").expect("proxy config");
        let quota = fetch_from_with_proxy("http://quota.invalid", &auth, NOW, Some(&proxy));
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        let requests = proxy_server.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.path == "CONNECT quota.invalid:80"),
            "proxy should receive CONNECT for the target host: {requests:?}"
        );
        let request = requests
            .iter()
            .find(|request| request.path == "/backend-api/wham/usage")
            .expect("tunneled usage request");
        assert_eq!(
            request.headers.get("authorization").map(String::as_str),
            Some("Bearer codex-token")
        );
        assert_eq!(
            request
                .headers
                .get("chatgpt-account-id")
                .map(String::as_str),
            Some("acct-1")
        );
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn fetch_bypasses_loopback_even_with_configured_proxy() {
        let auth = temp_auth(
            "proxy-bypass",
            json!({
                "auth_mode": "chatgpt",
                "tokens": {"access_token": "codex-token", "account_id": "acct-1"}
            }),
        );
        let server = MockServer::spawn(|_| MockResponse::ok(usage_fixture()));
        let proxy = crate::proxy::ProxyConfig::from_settings("http://127.0.0.1:9", "")
            .expect("proxy config");
        let quota = fetch_from_with_proxy(&server.base, &auth, NOW, Some(&proxy));
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(server.requests().len(), 1);
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn classifies_windows_by_duration_and_maps_spend_limit() {
        let value = json!({
            "plan_type": "team",
            "rate_limit": {
                "primary_window": {
                    "used_percent": 80,
                    "limit_window_seconds": 604800,
                    "reset_at": 1_800_604_800u64
                },
                "secondary_window": {
                    "used_percent": 20,
                    "limit_window_seconds": 18000,
                    "reset_at": 1_800_000_000u64
                }
            }
        });
        let quota = parse_usage(&value, NOW).expect("quota");
        assert_eq!(quota.windows[0].id, FIVE_HOUR_WINDOW);
        assert_eq!(quota.windows[0].used_percent, Some(20.0));
        assert_eq!(quota.windows[1].id, WEEKLY_WINDOW);
        assert_eq!(quota.windows[1].used_percent, Some(80.0));

        let value = json!({
            "plan_type": "team",
            "rate_limit": {"primary_window": null, "secondary_window": null},
            "spend_control": {
                "individual_limit": {
                    "unit": "usd",
                    "limit": "100",
                    "used": "12.34",
                    "reset_at": 1_800_000_000u64
                }
            }
        });
        let quota = parse_usage(&value, NOW).expect("spend quota");
        assert_eq!(quota.windows.len(), 1);
        let window = &quota.windows[0];
        assert_eq!(window.id, MONTHLY_WINDOW);
        assert_eq!(window.label.as_deref(), Some("Monthly spend"));
        assert_eq!(window.used, Some(12.34));
        assert_eq!(window.limit, Some(100.0));
        assert_eq!(window.remaining, Some(87.66));
        assert_eq!(window.unit.as_deref(), Some("usd"));
        assert!((window.used_percent.unwrap() - 12.34).abs() < 0.001);
    }

    #[test]
    fn api_key_auth_is_signed_out() {
        let auth = temp_auth(
            "apikey",
            json!({"auth_mode": "apikey", "OPENAI_API_KEY": "test-key"}),
        );
        let quota = fetch_from("http://127.0.0.1:9", &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));

        let value = json!({"rate_limit": {}});
        assert_eq!(
            parse_usage(&value, NOW).unwrap_err(),
            QuotaError::InvalidResponse
        );
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn maps_errors() {
        let auth = temp_auth("errors", json!({"tokens": {"access_token": "codex-token"}}));
        let server = MockServer::spawn(|_| MockResponse::status(401, json!({"error": "auth"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"error": "slow"})).header("Retry-After", "45")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(45_000)
            })
        );
        assert_eq!(quota.retry_after_ms, Some(45_000));

        let server = MockServer::spawn(|_| MockResponse::status(503, json!({"error": "down"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 503 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }
}
