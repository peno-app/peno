//! Read Qoder subscription usage from the CLI's local sign-in.
//!
//! Qoder encrypts `~/.qoder/.auth/user` with AES-128-CBC using the first 16
//! bytes of `machine_id` as both key and IV. Credentials are only decrypted
//! in memory; only the quota response and display name reach snapshots.

use std::path::{Path, PathBuf};

use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use base64::Engine;
use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    ADD_ON_CREDITS_WINDOW, CREDITS_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    SHARED_CREDITS_WINDOW, TOTAL_CREDITS_WINDOW, env_path, home_dir, now_ms, number, percent,
    request_json, timestamp_ms,
};

const DEFAULT_API_BASE: &str = "https://openapi.qoder.sh";
const AUTH_USER_FILE: &str = "user";
const AUTH_MACHINE_FILE: &str = "machine_id";

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let Some(auth_dir) = auth_dir() else {
        return ProviderQuota::error(ProviderKind::Qoder, QuotaError::NotSignedIn);
    };
    fetch_from_with_proxy(&api_base(), &auth_dir, now_ms(), proxy, configured)
}

#[cfg(test)]
pub(crate) fn fetch_from(api_base: &str, auth_dir: &Path, now_ms: u64) -> ProviderQuota {
    fetch_from_with_proxy(api_base, auth_dir, now_ms, None, || {})
}

fn fetch_from_with_proxy(
    api_base: &str,
    auth_dir: &Path,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let credentials = match read_credentials(auth_dir) {
        Ok(credentials) => credentials,
        Err(error) => return ProviderQuota::error(ProviderKind::Qoder, error),
    };
    let Some(token) = credentials.token else {
        return error_quota(credentials.account, QuotaError::NotSignedIn);
    };
    configured();
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/sash/api/v2/me/usage");
    let headers = [
        ("Authorization", format!("Bearer {token}")),
        ("Cosy-ClientType", "10".to_owned()),
        ("User-Agent", "Qoder".to_owned()),
    ];
    let body = match request_json("GET", &url, &headers, None, proxy) {
        Ok(body) => body,
        Err(error) => return error_quota(credentials.account, error),
    };
    match parse_usage(&body, credentials.account.clone(), now_ms) {
        Ok(quota) => quota,
        Err(error) => error_quota(credentials.account, error),
    }
}

struct Credentials {
    token: Option<String>,
    account: Option<String>,
}

fn read_credentials(auth_dir: &Path) -> Result<Credentials, QuotaError> {
    let encoded = std::fs::read_to_string(auth_dir.join(AUTH_USER_FILE))
        .map_err(|_| QuotaError::NotSignedIn)?;
    let machine_id = std::fs::read_to_string(auth_dir.join(AUTH_MACHINE_FILE))
        .map_err(|_| QuotaError::NotSignedIn)?;
    let value = decrypt_credentials(&encoded, &machine_id).ok_or(QuotaError::NotSignedIn)?;
    let token = text(value.get("security_oauth_token"))
        .or_else(|| text(value.get("access_token")))
        .map(str::to_owned);
    let account = text(value.get("name")).map(str::to_owned);
    Ok(Credentials { token, account })
}

pub(crate) fn decrypt_credentials(encoded: &str, machine_id: &str) -> Option<Value> {
    let key = machine_id.trim().as_bytes();
    if key.len() < 16 {
        return None;
    }
    let key: [u8; 16] = key[..16].try_into().ok()?;
    let mut cipher = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()?;
    if cipher.is_empty() || !cipher.len().is_multiple_of(16) {
        return None;
    }
    let iv = key;
    let plain = Aes128CbcDec::new(&key.into(), &iv.into())
        .decrypt_padded::<Pkcs7>(&mut cipher)
        .ok()?;
    serde_json::from_slice(plain).ok()
}

pub(crate) fn parse_usage(
    value: &Value,
    account: Option<String>,
    now_ms: u64,
) -> Result<ProviderQuota, QuotaError> {
    let display_mode = text(value.get("displayMode")).or_else(|| text(value.get("display_mode")));
    let enterprise = display_mode == Some("enterprise");
    if !enterprise && display_mode.is_some_and(|mode| mode != "qoder") {
        return Err(QuotaError::InvalidResponse);
    }
    let usage = if enterprise {
        value
            .get("enterpriseQuota")
            .or_else(|| value.get("enterprise_quota"))
    } else {
        value.get("qoderUsage").or_else(|| value.get("qoder_usage"))
    };
    let usage = usage
        .and_then(Value::as_object)
        .ok_or(QuotaError::InvalidResponse)?;
    let has_pool_field = [
        ("userQuota", "user_quota"),
        ("addOnQuota", "add_on_quota"),
        ("orgResourcePackage", "org_resource_package"),
    ]
    .iter()
    .any(|(camel, snake)| usage.contains_key(*camel) || usage.contains_key(*snake));
    let dedicated = field(
        usage,
        "dedicatedResourcePackages",
        "dedicated_resource_packages",
    )
    .and_then(Value::as_array);

    let expires_at = timestamp_ms(field(usage, "expiresAt", "expires_at"));
    let mut turn = Vec::new();
    for (camel, snake, id, name) in [
        ("userQuota", "user_quota", CREDITS_WINDOW, "Credits"),
        (
            "addOnQuota",
            "add_on_quota",
            ADD_ON_CREDITS_WINDOW,
            "Add-on credits",
        ),
        (
            "orgResourcePackage",
            "org_resource_package",
            SHARED_CREDITS_WINDOW,
            "Shared credits",
        ),
    ] {
        let source = usage.get(camel).or_else(|| usage.get(snake));
        let Some(source) = source else {
            continue;
        };
        let resets_at = (id == CREDITS_WINDOW).then_some(expires_at).flatten();
        if let Some(window) = parse_pool(source, id, name, resets_at) {
            turn.push(window);
        }
    }

    let mut windows = Vec::new();
    if turn.len() > 1 && turn.iter().all(|window| window.unit == turn[0].unit) {
        let used = turn.iter().filter_map(|window| window.used).sum();
        let limit = turn.iter().filter_map(|window| window.limit).sum();
        let remaining = turn.iter().filter_map(|window| window.remaining).sum();
        let resets_at = if turn.iter().any(|window| window.resets_at_ms.is_some()) {
            expires_at
        } else {
            None
        };
        windows.push(QuotaWindow {
            id: TOTAL_CREDITS_WINDOW.to_owned(),
            label: Some("Total credits".to_owned()),
            used_percent: Some(percent(used, limit)),
            used: Some(used),
            limit: Some(limit),
            remaining: Some(remaining),
            unit: turn[0].unit.clone(),
            resets_at_ms: resets_at,
        });
    }
    windows.extend(turn);

    for package in dedicated.into_iter().flatten() {
        let label = package_title(package)
            .or_else(|| text(package.get("name")))
            .unwrap_or("Dedicated credits");
        let mut index = 0usize;
        let id = loop {
            let candidate = if index == 0 {
                "dedicated_credits".to_owned()
            } else {
                format!("dedicated_credits_{}", index + 1)
            };
            if !windows.iter().any(|window| window.id == candidate) {
                break candidate;
            }
            index += 1;
        };
        if let Some(window) = parse_pool(package, &id, label, None) {
            windows.push(window);
        }
    }

    if windows.is_empty() && !enterprise {
        let zero = [
            ("userQuota", "user_quota"),
            ("addOnQuota", "add_on_quota"),
            ("orgResourcePackage", "org_resource_package"),
        ]
        .iter()
        .any(|(camel, snake)| {
            usage
                .get(*camel)
                .or_else(|| usage.get(*snake))
                .and_then(Value::as_object)
                .is_some_and(|pool| {
                    number(pool.get("total"))
                        .or_else(|| number(pool.get("cap")))
                        .is_some_and(|total| total <= 0.0)
                })
        });
        if zero {
            windows.push(QuotaWindow {
                id: CREDITS_WINDOW.to_owned(),
                label: None,
                used_percent: Some(100.0),
                used: Some(0.0),
                limit: Some(0.0),
                remaining: Some(0.0),
                unit: Some("credits".to_owned()),
                resets_at_ms: None,
            });
        }
    }
    let exceeded = field(usage, "isQuotaExceeded", "is_quota_exceeded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if enterprise && exceeded && windows.is_empty() {
        windows.push(QuotaWindow {
            id: "usage_limit".to_owned(),
            label: Some("Usage limit".to_owned()),
            used_percent: Some(100.0),
            used: None,
            limit: None,
            remaining: None,
            unit: None,
            resets_at_ms: None,
        });
    }

    if !enterprise && !has_pool_field && windows.is_empty() {
        return Err(QuotaError::InvalidResponse);
    }

    let plan = if enterprise {
        Some("Enterprise".to_owned())
    } else {
        field(usage, "userType", "user_type")
            .and_then(Value::as_str)
            .map(plan_name)
    };
    Ok(ProviderQuota {
        provider: ProviderKind::Qoder,
        account,
        plan,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn parse_pool(
    value: &Value,
    id: &str,
    name: &str,
    resets_at_ms: Option<u64>,
) -> Option<QuotaWindow> {
    let pool = value.as_object()?;
    let total = number(pool.get("total")).or_else(|| number(pool.get("cap")))?;
    if total <= 0.0 {
        return None;
    }
    let used = number(pool.get("used"))
        .or_else(|| number(pool.get("remaining")).map(|remaining| total - remaining))?;
    if used < 0.0 {
        return None;
    }
    let used = used.min(total);
    let unit = pool
        .get("unit")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|unit| !unit.is_empty())
        .unwrap_or("credits");
    Some(QuotaWindow {
        id: id.to_owned(),
        label: Some(name.to_owned()),
        used_percent: Some(percent(used, total)),
        used: Some(used),
        limit: Some(total),
        remaining: Some((total - used).max(0.0)),
        unit: Some(unit.to_owned()),
        resets_at_ms,
    })
}

fn package_title(package: &Value) -> Option<&str> {
    let labels = field(package.as_object()?, "displayLabels", "display_labels")?.as_array()?;
    let title = labels.iter().find(|label| {
        label
            .get("dimension")
            .and_then(Value::as_str)
            .is_some_and(|dimension| dimension.trim().eq_ignore_ascii_case("title"))
    })?;
    let i18n = field(title.as_object()?, "valueI18n", "value_i18n")?.as_object()?;
    let mut values: Vec<(String, &str)> = i18n
        .iter()
        .filter_map(|(key, value)| {
            value
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| (key.trim().replace('_', "-").to_ascii_lowercase(), text))
        })
        .collect();
    values.sort_by(|left, right| left.0.cmp(&right.0));
    values
        .iter()
        .find(|(key, _)| key == "en-us")
        .or_else(|| {
            values
                .iter()
                .find(|(key, _)| key == "en" || key.starts_with("en-"))
        })
        .or_else(|| values.first())
        .map(|(_, text)| *text)
}

fn field<'a>(
    object: &'a serde_json::Map<String, Value>,
    camel: &str,
    snake: &str,
) -> Option<&'a Value> {
    object.get(camel).or_else(|| object.get(snake))
}

fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn plan_name(raw: &str) -> String {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if matches!(lower.as_str(), "personal_standard" | "free") {
        return "Free".to_owned();
    }
    let suffix = lower
        .strip_prefix("personal_")
        .or_else(|| lower.strip_prefix("team_"));
    match suffix {
        Some(suffix) if !suffix.is_empty() => title_case(suffix),
        _ => raw.to_owned(),
    }
}

fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn error_quota(account: Option<String>, error: QuotaError) -> ProviderQuota {
    let mut quota = ProviderQuota::error(ProviderKind::Qoder, error);
    quota.account = account;
    quota
}

fn auth_dir() -> Option<PathBuf> {
    if let Some(path) = env_path("NSH_PENO_QODER_AUTH_DIR") {
        return Some(path);
    }
    Some(home_dir()?.join(".qoder").join(".auth"))
}

fn api_base() -> String {
    std::env::var("NSH_PENO_QODER_API")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_API_BASE.to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
    use serde_json::json;

    use super::*;
    use crate::quota::test_support::{MockResponse, MockServer};
    use crate::quota::{QuotaError, QuotaStatus};

    const NOW: u64 = 1_795_000_000_000;
    const MACHINE_ID: &str = "0123456789abcdef-1234-5678-90ab-0123456789ab";

    fn encrypt_credentials(plain: &Value, machine_id: &str) -> String {
        type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
        let key: [u8; 16] = machine_id.as_bytes()[..16].try_into().unwrap();
        let plain = plain.to_string();
        let mut buffer = vec![0u8; plain.len() + 16];
        buffer[..plain.len()].copy_from_slice(plain.as_bytes());
        let encrypted = Aes128CbcEnc::new(&key.into(), &key.into())
            .encrypt_padded::<Pkcs7>(&mut buffer, plain.len())
            .unwrap();
        base64::engine::general_purpose::STANDARD.encode(encrypted)
    }

    fn temp_auth(tag: &str, plain: &Value, machine_id: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("peno-qoder-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let auth = dir.join(".qoder/.auth");
        std::fs::create_dir_all(&auth).unwrap();
        std::fs::write(auth.join("user"), encrypt_credentials(plain, machine_id)).unwrap();
        std::fs::write(auth.join("machine_id"), machine_id).unwrap();
        auth
    }

    fn usage_fixture() -> Value {
        json!({
            "displayMode": "qoder",
            "qoderUsage": {
                "userType": "personal_ultra",
                "expiresAt": 1_800_000_000_000u64,
                "isQuotaExceeded": false,
                "userQuota": {"total": 20000, "used": 19189, "remaining": 811, "unit": "credits"},
                "addOnQuota": {"total": 2000, "used": 100, "remaining": 1900, "unit": "credits"},
                "orgResourcePackage": null,
                "dedicatedResourcePackages": [
                    {
                        "name": "act-20261203-307",
                        "total": 100,
                        "used": 25,
                        "unit": "credits",
                        "expiresAt": 1_800_100_000_000u64,
                        "displayLabels": [{
                            "dimension": "title",
                            "valueI18n": {"zh-cn": "国产模型", "en-us": "SOTA"}
                        }]
                    }
                ]
            }
        })
    }

    #[test]
    fn decrypts_credentials_and_parses_usage_windows() {
        let auth = temp_auth(
            "ok",
            &json!({
                "name": "Qoder User",
                "security_oauth_token": "qoder-token",
                "access_token": "fallback-token"
            }),
            MACHINE_ID,
        );
        let server = MockServer::spawn(|_| MockResponse::ok(usage_fixture()));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.account.as_deref(), Some("Qoder User"));
        assert_eq!(quota.plan.as_deref(), Some("Ultra"));
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert!(quota.error.is_none());

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/sash/api/v2/me/usage");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer qoder-token")
        );
        assert_eq!(
            requests[0]
                .headers
                .get("cosy-clienttype")
                .map(String::as_str),
            Some("10")
        );
        assert_eq!(
            requests[0].headers.get("user-agent").map(String::as_str),
            Some("Qoder")
        );

        assert_eq!(quota.windows.len(), 4, "{:?}", quota.windows);
        let total = &quota.windows[0];
        assert_eq!(total.id, TOTAL_CREDITS_WINDOW);
        assert_eq!(total.limit, Some(22000.0));
        assert_eq!(total.used, Some(19289.0));
        assert_eq!(total.remaining, Some(2711.0));
        assert_eq!(total.resets_at_ms, Some(1_800_000_000_000));
        assert!((total.used_percent.unwrap() - 87.677272).abs() < 0.001);

        let credits = &quota.windows[1];
        assert_eq!(credits.id, CREDITS_WINDOW);
        assert_eq!(credits.used, Some(19189.0));
        assert_eq!(credits.limit, Some(20000.0));
        assert!((credits.used_percent.unwrap() - 95.945).abs() < 0.001);
        assert_eq!(credits.resets_at_ms, Some(1_800_000_000_000));

        let add_on = &quota.windows[2];
        assert_eq!(add_on.id, ADD_ON_CREDITS_WINDOW);
        assert_eq!(add_on.used, Some(100.0));
        assert_eq!(add_on.limit, Some(2000.0));
        assert_eq!(add_on.resets_at_ms, None);

        let dedicated = &quota.windows[3];
        assert_eq!(dedicated.id, "dedicated_credits");
        assert_eq!(dedicated.label.as_deref(), Some("SOTA"));
        assert_eq!(dedicated.used_percent, Some(25.0));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn parses_regional_and_free_plans() {
        let mut value = usage_fixture();
        value["qoderUsage"]["userType"] = json!("personal_standard");
        value["qoderUsage"]["userQuota"] = json!({"total": 0, "used": 0, "unit": "credits"});
        value["qoderUsage"]["addOnQuota"] = Value::Null;
        value["qoderUsage"]["dedicatedResourcePackages"] = json!([]);
        let quota = parse_usage(&value, None, NOW).expect("free quota");
        assert_eq!(quota.plan.as_deref(), Some("Free"));
        assert_eq!(quota.windows.len(), 1);
        assert_eq!(quota.windows[0].used_percent, Some(100.0));

        let mut value = usage_fixture();
        value["qoderUsage"]["userType"] = json!("team_pro");
        let quota = parse_usage(&value, None, NOW).expect("team quota");
        assert_eq!(quota.plan.as_deref(), Some("Pro"));
    }

    #[test]
    fn rejects_missing_usage_or_bad_auth() {
        let auth = temp_auth(
            "bad-auth",
            &json!({"name": "Qoder User", "security_oauth_token": "qoder-token"}),
            MACHINE_ID,
        );
        std::fs::write(auth.join("machine_id"), "wrong-machine-id-1234").unwrap();
        let quota = fetch_from("http://127.0.0.1:9", &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));

        let error = parse_usage(&json!({"displayMode": "qoder"}), None, NOW).unwrap_err();
        assert_eq!(error, QuotaError::InvalidResponse);
        let error = parse_usage(
            &json!({"displayMode": "other", "qoderUsage": {}}),
            None,
            NOW,
        )
        .unwrap_err();
        assert_eq!(error, QuotaError::InvalidResponse);
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn maps_http_errors_and_rate_limits() {
        let auth = temp_auth(
            "errors",
            &json!({"name": "Qoder User", "security_oauth_token": "qoder-token"}),
            MACHINE_ID,
        );
        let server = MockServer::spawn(|_| MockResponse::status(401, json!({"error": "auth"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));
        assert_eq!(quota.account.as_deref(), Some("Qoder User"));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"error": "slow"})).header("Retry-After", "60")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(60_000)
            })
        );
        assert_eq!(quota.retry_after_ms, Some(60_000));

        let server = MockServer::spawn(|_| MockResponse::status(503, json!({"error": "down"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 503 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap().parent().unwrap());
    }
}
