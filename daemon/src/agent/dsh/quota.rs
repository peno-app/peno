//! Read DeepSeek API balance for DeepSeek Harness from `~/.dsh/.credentials.yaml`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    ProviderQuota, QuotaError, QuotaStatus, QuotaWindow, env_path, env_string, home_dir, now_ms,
    number, request_json,
};

const DEFAULT_API_BASE: &str = "https://api.deepseek.com";

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let key = match read_key() {
        Ok(key) => key,
        Err(error) => return ProviderQuota::error(ProviderKind::Dsh, error),
    };
    configured();
    fetch_with(&api_base(), &key, now_ms(), proxy)
}

#[cfg(test)]
fn fetch_from(api_base: &str, credentials_path: &Path, now_ms: u64) -> ProviderQuota {
    let key = match read_key_file(credentials_path) {
        Ok(key) => key,
        Err(error) => return ProviderQuota::error(ProviderKind::Dsh, error),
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
    let url = format!("{base}/user/balance");
    let headers = [("Authorization", format!("Bearer {key}"))];
    let value = match request_json("GET", &url, &headers, None, proxy) {
        Ok(value) => value,
        Err(error) => return ProviderQuota::error(ProviderKind::Dsh, error),
    };
    match parse_balance(&value, now_ms) {
        Ok(quota) => quota,
        Err(error) => ProviderQuota::error(ProviderKind::Dsh, error),
    }
}

pub(crate) fn parse_balance(value: &Value, now_ms: u64) -> Result<ProviderQuota, QuotaError> {
    let data = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    let available = data
        .get("is_available")
        .and_then(Value::as_bool)
        .ok_or(QuotaError::InvalidResponse)?;
    let infos = data
        .get("balance_infos")
        .and_then(Value::as_array)
        .ok_or(QuotaError::InvalidResponse)?;
    let mut windows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for info in infos {
        let info = info.as_object().ok_or(QuotaError::InvalidResponse)?;
        let currency = info
            .get("currency")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|currency| !currency.is_empty())
            .ok_or(QuotaError::InvalidResponse)?
            .to_ascii_uppercase();
        if !seen.insert(currency.clone()) {
            return Err(QuotaError::InvalidResponse);
        }
        let total = number(info.get("total_balance")).ok_or(QuotaError::InvalidResponse)?;
        if total < 0.0 {
            return Err(QuotaError::InvalidResponse);
        }
        let lower = currency.to_ascii_lowercase();
        windows.push(QuotaWindow {
            id: format!("balance_{lower}"),
            label: Some(format!("Balance ({currency})")),
            used_percent: None,
            used: None,
            limit: None,
            remaining: Some(total),
            unit: Some(lower),
            resets_at_ms: None,
        });
    }
    if windows.is_empty() {
        return Err(if available {
            QuotaError::InvalidResponse
        } else {
            QuotaError::NoSubscription
        });
    }
    Ok(ProviderQuota {
        provider: ProviderKind::Dsh,
        account: None,
        plan: None,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn read_key() -> Result<String, QuotaError> {
    if let Some(path) = env_path("NSH_PENO_DSH_CREDENTIALS") {
        return read_key_file(&path);
    }
    if let Some(path) = credentials_path()
        && let Ok(key) = read_key_file(&path)
    {
        return Ok(key);
    }
    env_string("DEEPSEEK_API_KEY").ok_or(QuotaError::NotSignedIn)
}

fn credentials_path() -> Option<PathBuf> {
    if let Some(home) = env_path("DSH_HOME") {
        return Some(home.join(".credentials.yaml"));
    }
    Some(home_dir()?.join(".dsh").join(".credentials.yaml"))
}

fn read_key_file(path: &Path) -> Result<String, QuotaError> {
    let text = std::fs::read_to_string(path).map_err(|_| QuotaError::NotSignedIn)?;
    parse_credentials_yaml(&text).ok_or(QuotaError::NotSignedIn)
}

pub(crate) fn parse_credentials_yaml(text: &str) -> Option<String> {
    let mut in_refs = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if !in_refs {
            if trimmed == "refs:" {
                in_refs = true;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        if key.trim() != "DEEPSEEK_API_KEY" {
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|rest| rest.strip_suffix('\''))
            })
            .unwrap_or(value)
            .trim();
        if !value.is_empty() {
            return Some(value.to_owned());
        }
    }
    None
}

fn api_base() -> String {
    env_string("NSH_PENO_DEEPSEEK_API")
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

    fn temp_credentials(tag: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("peno-dsh-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".credentials.yaml");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn fetch_reads_yaml_key_and_parses_balances() {
        let auth = temp_credentials(
            "ok",
            "version: 1\nrefs:\n  DEEPSEEK_API_KEY: ds-key\n  OTHER: hidden\nrecords:\n  foo:\n    kind: grant\n",
        );
        let server = MockServer::spawn(|_| {
            MockResponse::ok(json!({
                "is_available": true,
                "balance_infos": [
                    {"currency": "CNY", "total_balance": "12.34", "granted_balance": "0.00", "topped_up_balance": "12.34"},
                    {"currency": "USD", "total_balance": "5.00", "granted_balance": "0.00", "topped_up_balance": "5.00"}
                ]
            }))
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert_eq!(quota.windows.len(), 2, "{:?}", quota.windows);
        assert_eq!(quota.windows[0].id, "balance_cny");
        assert_eq!(quota.windows[0].label.as_deref(), Some("Balance (CNY)"));
        assert_eq!(quota.windows[0].remaining, Some(12.34));
        assert_eq!(quota.windows[0].unit.as_deref(), Some("cny"));
        assert_eq!(quota.windows[0].used_percent, None);
        assert_eq!(quota.windows[1].id, "balance_usd");
        assert_eq!(quota.windows[1].remaining, Some(5.0));

        let requests = server.requests();
        assert_eq!(requests[0].path, "/user/balance");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer ds-key")
        );
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn missing_or_unknown_key_is_signed_out() {
        let auth = temp_credentials("missing-key", "refs:\n  OTHER: value\n");
        let quota = fetch_from("http://127.0.0.1:9", &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());

        let missing =
            std::env::temp_dir().join(format!("peno-dsh-quota-missing-{}", std::process::id()));
        let quota = fetch_from("http://127.0.0.1:9", &missing, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
    }

    #[test]
    fn maps_empty_balances_and_http_errors() {
        let auth = temp_credentials("errors", "refs:\n  DEEPSEEK_API_KEY: ds-key\n");
        let server = MockServer::spawn(|_| {
            MockResponse::ok(json!({"is_available": false, "balance_infos": []}))
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NoSubscription));

        let server = MockServer::spawn(|_| MockResponse::status(401, json!({"error": "auth"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"error": "slow"})).header("Retry-After", "20")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(20_000)
            })
        );

        let server = MockServer::spawn(|_| MockResponse::status(503, json!({"error": "down"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 503 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }
}
