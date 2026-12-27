//! Read OpenCode Go usage from the OpenCode CLI auth file or API key.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    FIVE_HOUR_WINDOW, MONTHLY_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    WEEKLY_WINDOW, env_path, env_string, home_dir, http_agent, map_ureq_error, now_ms, number,
    percent, retry_after_ms, timestamp_ms,
};

const DEFAULT_API_BASE: &str = "https://opencode.ai";

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let key = match read_key() {
        Ok(key) => key,
        Err(error) => return ProviderQuota::error(ProviderKind::OpenCode, error),
    };
    configured();
    fetch_with(&api_base(), &key, now_ms(), proxy)
}

#[cfg(test)]
fn fetch_from(api_base: &str, auth_path: &Path, now_ms: u64) -> ProviderQuota {
    let key = match read_key_file(auth_path) {
        Ok(key) => key,
        Err(error) => return ProviderQuota::error(ProviderKind::OpenCode, error),
    };
    fetch_with(api_base, &key, now_ms, None)
}

fn fetch_with(
    api_base: &str,
    key: &str,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
) -> ProviderQuota {
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/zen/go/v1/usage");
    let value = match fetch_json(&url, key, proxy) {
        Ok(value) => value,
        Err(error) => return ProviderQuota::error(ProviderKind::OpenCode, error),
    };
    match parse_usage(&value, now_ms) {
        Ok(quota) => quota,
        Err(error) => ProviderQuota::error(ProviderKind::OpenCode, error),
    }
}

fn fetch_json(url: &str, key: &str, proxy: Option<&ProxyConfig>) -> Result<Value, QuotaError> {
    let mut response = http_agent(proxy, url)
        .get(url)
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .header("User-Agent", "opencode")
        .call()
        .map_err(map_ureq_error)?;
    let status = response.status().as_u16();
    let retry_after = retry_after_ms(response.headers());
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(map_ureq_error)?;
    let value: Value = if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body).unwrap_or(Value::Null)
    };
    let error_type = value
        .get("error")
        .and_then(|error| error.get("type"))
        .and_then(Value::as_str);
    if status == 401 || error_type == Some("AuthError") {
        return Err(QuotaError::Unauthorized);
    }
    if error_type == Some("EntitlementError") || status == 403 {
        return Err(QuotaError::NoSubscription);
    }
    if status == 429 {
        return Err(QuotaError::RateLimited {
            retry_after_ms: retry_after,
        });
    }
    if !(200..300).contains(&status) {
        return Err(QuotaError::Http { status });
    }
    if value.is_null() {
        return Err(QuotaError::InvalidResponse);
    }
    Ok(value)
}

pub(crate) fn parse_usage(value: &Value, now_ms: u64) -> Result<ProviderQuota, QuotaError> {
    let object = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    if object.contains_key("access") && object.get("access").is_some_and(Value::is_null) {
        return Err(QuotaError::NoSubscription);
    }
    let mut windows = Vec::new();
    if let Some(usage) = object.get("usage").and_then(Value::as_object) {
        for (field, id) in [
            ("rolling", FIVE_HOUR_WINDOW),
            ("weekly", WEEKLY_WINDOW),
            ("monthly", MONTHLY_WINDOW),
        ] {
            if let Some(window) = percent_window(usage.get(field), id) {
                windows.push(window);
            }
        }
    } else if let Some(meters) = object
        .get("access")
        .and_then(|access| access.get("meters"))
        .and_then(Value::as_object)
    {
        for (field, id) in [
            ("fiveHour", FIVE_HOUR_WINDOW),
            ("week", WEEKLY_WINDOW),
            ("month", MONTHLY_WINDOW),
        ] {
            if let Some(window) = meter_window(meters.get(field), id) {
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        return Err(QuotaError::InvalidResponse);
    }
    Ok(ProviderQuota {
        provider: ProviderKind::OpenCode,
        account: None,
        plan: Some("Go".to_owned()),
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn percent_window(raw: Option<&Value>, id: &str) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    let used = number(raw.get("percent"))?;
    Some(QuotaWindow {
        id: id.to_owned(),
        label: None,
        used_percent: Some(used.clamp(0.0, 100.0)),
        used: None,
        limit: None,
        remaining: None,
        unit: None,
        resets_at_ms: timestamp_ms(raw.get("resetsAt").or_else(|| raw.get("resets_at"))),
    })
}

fn meter_window(raw: Option<&Value>, id: &str) -> Option<QuotaWindow> {
    let raw = raw?.as_object()?;
    let used = number(raw.get("usedMicroCents"))?;
    let limit = number(raw.get("limitMicroCents"))?;
    if limit <= 0.0 || used < 0.0 {
        return None;
    }
    Some(QuotaWindow {
        id: id.to_owned(),
        label: None,
        used_percent: Some(percent(used, limit)),
        used: None,
        limit: None,
        remaining: None,
        unit: None,
        resets_at_ms: timestamp_ms(raw.get("resetsAt").or_else(|| raw.get("resets_at"))),
    })
}

fn read_key() -> Result<String, QuotaError> {
    if let Some(path) = env_path("NSH_PENO_OPENCODE_AUTH") {
        return read_key_file(&path);
    }
    if let Some(content) = env_string("OPENCODE_AUTH_CONTENT") {
        let value: Value = serde_json::from_str(&content).map_err(|_| QuotaError::NotSignedIn)?;
        if let Some(key) = key_from_auth_value(&value) {
            return Ok(key);
        }
    }
    for path in auth_candidates() {
        if path.exists()
            && let Ok(key) = read_key_file(&path)
        {
            return Ok(key);
        }
    }
    env_string("OPENCODE_API_KEY").ok_or(QuotaError::NotSignedIn)
}

fn read_key_file(path: &Path) -> Result<String, QuotaError> {
    let value = crate::quota::read_json(path).ok_or(QuotaError::NotSignedIn)?;
    key_from_auth_value(&value).ok_or(QuotaError::NotSignedIn)
}

fn key_from_auth_value(value: &Value) -> Option<String> {
    let object = value.as_object()?;
    let entry = object
        .get("opencode-go")
        .and_then(Value::as_object)
        .or_else(|| {
            (object.get("type").and_then(Value::as_str) == Some("api")).then_some(object)
        })?;
    if let Some(kind) = entry.get("type").and_then(Value::as_str)
        && kind != "api"
    {
        return None;
    }
    entry
        .get("key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
}

fn auth_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(data_home) = env_path("XDG_DATA_HOME") {
        paths.push(data_home.join("opencode").join("auth.json"));
    }
    if let Some(home) = home_dir() {
        paths.push(
            home.join(".local")
                .join("share")
                .join("opencode")
                .join("auth.json"),
        );
        paths.push(
            home.join("Library")
                .join("Application Support")
                .join("opencode")
                .join("auth.json"),
        );
        paths.push(home.join(".config").join("opencode").join("auth.json"));
    }
    paths
}

fn api_base() -> String {
    env_string("NSH_PENO_OPENCODE_API")
        .map(|value| value.trim_end_matches('/').to_owned())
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
            std::env::temp_dir().join(format!("peno-opencode-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("auth.json");
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    #[test]
    fn fetch_reads_api_key_and_parses_percent_windows() {
        let auth = temp_auth(
            "ok",
            json!({"opencode-go": {"type": "api", "key": "go-key"}}),
        );
        let server = MockServer::spawn(|_| {
            MockResponse::ok(json!({
                "usage": {
                    "rolling": {"percent": 25, "resetsAt": "2026-12-25T15:00:00Z"},
                    "weekly": {"percent": 60, "resetsAt": "2027-01-01T00:00:00Z"},
                    "monthly": {"percent": 10, "resetsAt": "2027-01-01T00:00:00Z"}
                }
            }))
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.plan.as_deref(), Some("Go"));
        assert_eq!(quota.windows.len(), 3, "{:?}", quota.windows);
        assert_eq!(quota.windows[0].id, FIVE_HOUR_WINDOW);
        assert_eq!(quota.windows[0].used_percent, Some(25.0));
        assert_eq!(quota.windows[0].resets_at_ms, Some(1_798_210_800_000));
        assert_eq!(quota.windows[1].id, WEEKLY_WINDOW);
        assert_eq!(quota.windows[1].used_percent, Some(60.0));
        assert_eq!(quota.windows[2].id, MONTHLY_WINDOW);
        assert_eq!(quota.windows[2].used_percent, Some(10.0));

        let requests = server.requests();
        assert_eq!(requests[0].path, "/zen/go/v1/usage");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer go-key")
        );
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn parses_status_meter_payload() {
        let value = json!({
            "access": {
                "meters": {
                    "fiveHour": {
                        "usedMicroCents": 12,
                        "limitMicroCents": 100,
                        "resetsAt": "2026-12-25T15:00:00Z"
                    },
                    "week": {
                        "usedMicroCents": 20,
                        "limitMicroCents": 80,
                        "resetsAt": "2027-01-01T00:00:00Z"
                    }
                }
            }
        });
        let quota = parse_usage(&value, NOW).expect("quota");
        assert_eq!(quota.windows.len(), 2);
        assert_eq!(quota.windows[0].used_percent, Some(12.0));
        assert_eq!(quota.windows[1].used_percent, Some(25.0));
    }

    #[test]
    fn maps_auth_and_entitlement_errors() {
        let auth = temp_auth(
            "errors",
            json!({"opencode-go": {"type": "api", "key": "go-key"}}),
        );
        let server = MockServer::spawn(|_| {
            MockResponse::status(401, json!({"error": {"type": "AuthError"}}))
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let server = MockServer::spawn(|_| {
            MockResponse::status(403, json!({"error": {"type": "EntitlementError"}}))
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NoSubscription));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"error": {"type": "RateLimitError"}}))
                .header("Retry-After", "15")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(15_000)
            })
        );

        let server = MockServer::spawn(|_| MockResponse::ok(json!({"access": null})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NoSubscription));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn missing_auth_is_signed_out() {
        let missing = std::env::temp_dir().join(format!(
            "peno-opencode-quota-missing-{}",
            std::process::id()
        ));
        let quota = fetch_from("http://127.0.0.1:9", &missing, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
    }
}
