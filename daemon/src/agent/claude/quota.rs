//! Read Claude Code subscription usage from the OAuth usage endpoint.

use std::path::Path;
#[cfg(target_os = "macos")]
use std::time::Duration;

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
#[cfg(target_os = "macos")]
use crate::quota::run_process;
use crate::quota::{
    FIVE_HOUR_WINDOW, MONTHLY_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    WEEKLY_WINDOW, env_path, home_dir, now_ms, number, percent, request_json, timestamp_ms,
};

const DEFAULT_API_BASE: &str = "https://api.anthropic.com";
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
#[cfg(target_os = "macos")]
const KEYCHAIN_TIMEOUT: Duration = Duration::from_secs(3);

struct Credentials {
    token: String,
    plan: Option<String>,
}

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let credentials = match read_default_credentials() {
        Ok(credentials) => credentials,
        Err(error) => return ProviderQuota::error(ProviderKind::Claude, error),
    };
    configured();
    fetch_with(&api_base(), credentials, now_ms(), proxy)
}

#[cfg(test)]
fn fetch_from(api_base: &str, auth_path: &Path, now_ms: u64) -> ProviderQuota {
    let credentials = match read_credentials_file(auth_path) {
        Ok(credentials) => credentials,
        Err(error) => return ProviderQuota::error(ProviderKind::Claude, error),
    };
    fetch_with(api_base, credentials, now_ms, None)
}

fn fetch_with(
    api_base: &str,
    credentials: Credentials,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
) -> ProviderQuota {
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/api/oauth/usage");
    let headers = [
        ("Authorization", format!("Bearer {}", credentials.token)),
        ("anthropic-beta", "oauth-2025-04-20".to_owned()),
        ("User-Agent", "claude-code/2.1.0".to_owned()),
    ];
    let body = match request_json("GET", &url, &headers, None, proxy) {
        Ok(body) => body,
        Err(error) => return ProviderQuota::error(ProviderKind::Claude, error),
    };
    match parse_usage(&body, credentials.plan, now_ms) {
        Ok(quota) => quota,
        Err(error) => ProviderQuota::error(ProviderKind::Claude, error),
    }
}

pub(crate) fn parse_usage(
    value: &Value,
    plan: Option<String>,
    now_ms: u64,
) -> Result<ProviderQuota, QuotaError> {
    let data = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    let known = [
        "five_hour",
        "seven_day",
        "fable_weekly",
        "fable_seven_day",
        "seven_day_fable",
        "limits",
        "spend",
        "extra_usage",
    ]
    .iter()
    .any(|key| data.contains_key(*key));
    if !known {
        return Err(QuotaError::InvalidResponse);
    }

    let mut windows = Vec::new();
    if let Some(window) = parse_window(data.get("five_hour"), FIVE_HOUR_WINDOW, None) {
        windows.push(window);
    }
    if let Some(window) = parse_window(data.get("seven_day"), WEEKLY_WINDOW, None) {
        windows.push(window);
    }
    if let Some(window) = parse_fable_window(data) {
        windows.push(window);
    }
    let has_plan_windows = !windows.is_empty();
    if let Some(window) = spend_window(data, has_plan_windows) {
        windows.push(window);
    }

    Ok(ProviderQuota {
        provider: ProviderKind::Claude,
        account: None,
        plan,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn parse_window(raw: Option<&Value>, id: &str, label: Option<&str>) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    let used = number(raw.get("utilization")).or_else(|| number(raw.get("used_percentage")))?;
    Some(QuotaWindow {
        id: id.to_owned(),
        label: label.map(str::to_owned),
        used_percent: Some(used.clamp(0.0, 100.0)),
        used: None,
        limit: None,
        remaining: None,
        unit: None,
        resets_at_ms: timestamp_ms(raw.get("resets_at")),
    })
}

fn parse_fable_window(data: &serde_json::Map<String, Value>) -> Option<QuotaWindow> {
    if let Some(limits) = data.get("limits").and_then(Value::as_array)
        && let Some(limit) = limits.iter().find(|limit| {
            limit.get("kind").and_then(Value::as_str) == Some("weekly_scoped")
                && limit
                    .get("scope")
                    .and_then(|scope| scope.get("model"))
                    .and_then(|model| model.get("display_name"))
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case("fable"))
                && number(limit.get("percent")).is_some()
        })
    {
        return Some(QuotaWindow {
            id: "fable_weekly".to_owned(),
            label: Some("Fable weekly".to_owned()),
            used_percent: number(limit.get("percent")).map(|value| value.clamp(0.0, 100.0)),
            used: None,
            limit: None,
            remaining: None,
            unit: None,
            resets_at_ms: timestamp_ms(limit.get("resets_at")),
        });
    }
    for key in ["fable_weekly", "fable_seven_day", "seven_day_fable"] {
        if let Some(window) = parse_window(data.get(key), "fable_weekly", Some("Fable weekly")) {
            return Some(window);
        }
    }
    None
}

fn spend_window(
    data: &serde_json::Map<String, Value>,
    has_plan_windows: bool,
) -> Option<QuotaWindow> {
    let id = if has_plan_windows {
        "extra_usage"
    } else {
        MONTHLY_WINDOW
    };
    let label = if has_plan_windows {
        "Extra usage"
    } else {
        "Monthly spend"
    };
    if let Some(spend) = data.get("spend").and_then(Value::as_object) {
        let used = money_major(spend.get("used"));
        let limit = money_major(spend.get("limit")).or_else(|| {
            spend
                .get("cap")
                .and_then(Value::as_object)
                .and_then(|cap| money_major(cap.get("money")))
        });
        let balance = money_major(spend.get("balance"));
        let currency = spend_currency(spend);
        let unit = Some(currency.to_ascii_lowercase());
        if let Some(limit) = limit.filter(|limit| *limit > 0.0) {
            let used = used.unwrap_or(0.0).max(0.0);
            let used_percent = number(spend.get("percent"))
                .map(|value| value.clamp(0.0, 100.0))
                .unwrap_or_else(|| percent(used, limit));
            return Some(QuotaWindow {
                id: id.to_owned(),
                label: Some(label.to_owned()),
                used_percent: Some(used_percent),
                used: Some(used),
                limit: Some(limit),
                remaining: Some((limit - used).max(0.0)),
                unit,
                resets_at_ms: None,
            });
        }
        if let Some(balance) = balance {
            return Some(QuotaWindow {
                id: id.to_owned(),
                label: Some(label.to_owned()),
                used_percent: None,
                used: None,
                limit: None,
                remaining: Some(balance.max(0.0)),
                unit,
                resets_at_ms: None,
            });
        }
    }
    let extra = data.get("extra_usage").and_then(Value::as_object)?;
    let decimals = number(extra.get("decimal_places"))
        .map(|value| value.trunc() as i32)
        .filter(|value| (0..=6).contains(value))
        .unwrap_or(2);
    let limit = number(extra.get("monthly_limit"))? / 10f64.powi(decimals);
    if limit <= 0.0 {
        return None;
    }
    let used = number(extra.get("used_credits")).unwrap_or(0.0) / 10f64.powi(decimals);
    let used_percent = number(extra.get("utilization"))
        .map(|value| value.clamp(0.0, 100.0))
        .unwrap_or_else(|| percent(used, limit));
    let currency = extra
        .get("currency")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|currency| !currency.is_empty())
        .unwrap_or("USD");
    Some(QuotaWindow {
        id: id.to_owned(),
        label: Some(label.to_owned()),
        used_percent: Some(used_percent),
        used: Some(used.max(0.0)),
        limit: Some(limit),
        remaining: Some((limit - used).max(0.0)),
        unit: Some(currency.to_ascii_lowercase()),
        resets_at_ms: None,
    })
}

fn money_major(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        Value::Object(object) => {
            let minor = number(object.get("amount_minor"))?;
            let exponent = number(object.get("exponent"))
                .map(|value| value.trunc() as i32)
                .filter(|value| (0..=6).contains(value))
                .unwrap_or(2);
            Some(minor / 10f64.powi(exponent))
        }
        _ => None,
    }
}

fn currency_field(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(|value| value.get("currency"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|currency| !currency.is_empty())
}

fn spend_currency(spend: &serde_json::Map<String, Value>) -> &str {
    currency_field(spend.get("used"))
        .or_else(|| currency_field(spend.get("limit")))
        .or_else(|| currency_field(spend.get("cap").and_then(|cap| cap.get("money"))))
        .or_else(|| currency_field(spend.get("balance")))
        .unwrap_or("USD")
}

fn read_default_credentials() -> Result<Credentials, QuotaError> {
    if let Some(path) = env_path("NSH_PENO_CLAUDE_AUTH") {
        return read_credentials_file(&path);
    }
    if let Some(dir) = env_path("CLAUDE_CONFIG_DIR") {
        return read_credentials_file(&dir.join(".credentials.json"));
    }
    if let Some(home) = home_dir() {
        let path = home.join(".claude").join(".credentials.json");
        if let Ok(credentials) = read_credentials_file(&path) {
            return Ok(credentials);
        }
    }
    #[cfg(target_os = "macos")]
    if keychain_allowed()
        && let Some(credentials) = read_keychain_credentials()
    {
        return Ok(credentials);
    }
    Err(QuotaError::NotSignedIn)
}

fn read_credentials_file(path: &Path) -> Result<Credentials, QuotaError> {
    let value = crate::quota::read_json(path).ok_or(QuotaError::NotSignedIn)?;
    parse_credentials(&value).ok_or(QuotaError::NotSignedIn)
}

fn parse_credentials(value: &Value) -> Option<Credentials> {
    let oauth = value.get("claudeAiOauth")?.as_object()?;
    let token = oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())?;
    let plan = oauth
        .get("subscriptionType")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .map(|plan| plan_name(plan, oauth.get("rateLimitTier").and_then(Value::as_str)));
    Some(Credentials {
        token: token.to_owned(),
        plan,
    })
}

fn plan_name(subscription: &str, tier: Option<&str>) -> String {
    let lower = subscription.to_ascii_lowercase();
    match lower.as_str() {
        "max" => match tier.and_then(max_multiplier) {
            Some(multiplier) => format!("Max {multiplier}x"),
            None => "Max".to_owned(),
        },
        "pro" => "Pro".to_owned(),
        "team" => "Team".to_owned(),
        "enterprise" => "Enterprise".to_owned(),
        "free" => "Free".to_owned(),
        _ => subscription.to_owned(),
    }
}

fn max_multiplier(tier: &str) -> Option<String> {
    tier.split(['_', '-'])
        .find(|part| {
            let Some(digits) = part.strip_suffix(['x', 'X']) else {
                return false;
            };
            !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
        })
        .and_then(|part| part.strip_suffix(['x', 'X']))
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn keychain_allowed() -> bool {
    let real_home = env_path("HOME").or_else(|| env_path("USERPROFILE"));
    match env_path("NSH_PENO_HOME") {
        None => true,
        Some(home) => Some(&home) == real_home.as_ref(),
    }
}

#[cfg(target_os = "macos")]
fn read_keychain_credentials() -> Option<Credentials> {
    let output = run_process(
        "security",
        &["find-generic-password", "-s", KEYCHAIN_SERVICE, "-w"],
        KEYCHAIN_TIMEOUT,
    );
    if output.failed || output.timed_out || output.code != Some(0) {
        return None;
    }
    let value: Value = serde_json::from_str(output.stdout.trim()).ok()?;
    parse_credentials(&value)
}

fn api_base() -> String {
    std::env::var("NSH_PENO_CLAUDE_API")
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
            std::env::temp_dir().join(format!("peno-claude-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".credentials.json");
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    fn usage_fixture() -> Value {
        json!({
            "five_hour": {"utilization": 13, "resets_at": "2026-12-25T15:00:00Z"},
            "seven_day": {"utilization": 42.5, "resets_at": 1_800_000_000u64},
            "limits": [{
                "kind": "weekly_scoped",
                "percent": 7,
                "resets_at": 1_800_000_100u64,
                "scope": {"model": {"display_name": "Fable"}}
            }],
            "spend": {
                "used": {"amount_minor": 1234, "currency": "USD", "exponent": 2},
                "limit": {"amount_minor": 5000, "currency": "USD", "exponent": 2},
                "percent": 24.68
            }
        })
    }

    #[test]
    fn fetch_reads_oauth_credentials_and_parses_windows() {
        let auth = temp_auth(
            "ok",
            json!({
                "claudeAiOauth": {
                    "accessToken": "claude-token",
                    "subscriptionType": "max",
                    "rateLimitTier": "default_claude_max_20x"
                }
            }),
        );
        let server = MockServer::spawn(|_| MockResponse::ok(usage_fixture()));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.plan.as_deref(), Some("Max 20x"));
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert_eq!(quota.windows.len(), 4, "{:?}", quota.windows);

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/api/oauth/usage");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer claude-token")
        );
        assert_eq!(
            requests[0]
                .headers
                .get("anthropic-beta")
                .map(String::as_str),
            Some("oauth-2025-04-20")
        );
        assert_eq!(
            requests[0].headers.get("user-agent").map(String::as_str),
            Some("claude-code/2.1.0")
        );

        let five = &quota.windows[0];
        assert_eq!(five.id, FIVE_HOUR_WINDOW);
        assert_eq!(five.used_percent, Some(13.0));
        assert_eq!(five.resets_at_ms, Some(1_798_210_800_000));

        let weekly = &quota.windows[1];
        assert_eq!(weekly.id, WEEKLY_WINDOW);
        assert_eq!(weekly.used_percent, Some(42.5));
        assert_eq!(weekly.resets_at_ms, Some(1_800_000_000_000));

        let fable = &quota.windows[2];
        assert_eq!(fable.id, "fable_weekly");
        assert_eq!(fable.label.as_deref(), Some("Fable weekly"));
        assert_eq!(fable.used_percent, Some(7.0));
        assert_eq!(fable.resets_at_ms, Some(1_800_000_100_000));

        let extra = &quota.windows[3];
        assert_eq!(extra.id, "extra_usage");
        assert_eq!(extra.used, Some(12.34));
        assert_eq!(extra.limit, Some(50.0));
        assert_eq!(extra.remaining, Some(37.66));
        assert_eq!(extra.used_percent, Some(24.68));
        assert_eq!(extra.unit.as_deref(), Some("usd"));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn spend_only_plan_maps_to_monthly_window_and_legacy_extra_usage() {
        let quota = parse_usage(
            &json!({
                "five_hour": null,
                "seven_day": null,
                "extra_usage": {
                    "monthly_limit": 10000,
                    "used_credits": 2500,
                    "decimal_places": 2,
                    "currency": "USD"
                }
            }),
            Some("Pro".to_owned()),
            NOW,
        )
        .expect("quota");
        assert_eq!(quota.plan.as_deref(), Some("Pro"));
        assert_eq!(quota.windows.len(), 1);
        let window = &quota.windows[0];
        assert_eq!(window.id, MONTHLY_WINDOW);
        assert_eq!(window.label.as_deref(), Some("Monthly spend"));
        assert_eq!(window.used, Some(25.0));
        assert_eq!(window.limit, Some(100.0));
        assert_eq!(window.remaining, Some(75.0));
        assert_eq!(window.used_percent, Some(25.0));
        assert_eq!(window.unit.as_deref(), Some("usd"));
    }

    #[test]
    fn missing_credentials_are_signed_out() {
        let missing =
            std::env::temp_dir().join(format!("peno-claude-quota-missing-{}", std::process::id()));
        let quota = fetch_from("http://127.0.0.1:9", &missing, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));

        let auth = temp_auth(
            "no-token",
            json!({"claudeAiOauth": {"subscriptionType": "pro"}}),
        );
        let quota = fetch_from("http://127.0.0.1:9", &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn maps_errors_and_bad_responses() {
        let auth = temp_auth(
            "errors",
            json!({"claudeAiOauth": {"accessToken": "claude-token", "subscriptionType": "pro"}}),
        );
        let server = MockServer::spawn(|_| MockResponse::status(401, json!({"error": "auth"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let server = MockServer::spawn(|_| MockResponse::ok(json!({"unexpected": true})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::InvalidResponse));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"error": "slow"})).header("Retry-After", "90")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(90_000)
            })
        );
        assert_eq!(quota.retry_after_ms, Some(90_000));

        let server = MockServer::spawn(|_| MockResponse::status(500, json!({"error": "down"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 500 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn formats_plan_names() {
        assert_eq!(plan_name("max", Some("default_claude_max_20x")), "Max 20x");
        assert_eq!(plan_name("max", Some("default_claude_max_5x")), "Max 5x");
        assert_eq!(plan_name("max", None), "Max");
        assert_eq!(plan_name("pro", None), "Pro");
        assert_eq!(plan_name("team", None), "Team");
        assert_eq!(plan_name("custom", None), "custom");
    }
}
