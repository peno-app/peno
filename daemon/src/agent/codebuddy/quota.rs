//! Read CodeBuddy / WorkBuddy subscription usage from the desktop sign-in.
//!
//! The desktop keeps plain `.info` JSON in `CodeBuddyExtension/Data/Public/auth`
//! while credential protection is off. Encrypted `$wbEncrypted` tokens are
//! treated as signed out; credentials only live in memory.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    CREDITS_WINDOW, EXTRA_CREDITS_WINDOW, PREPAID_CREDITS_WINDOW, ProviderQuota, QuotaError,
    QuotaStatus, QuotaWindow, TOTAL_CREDITS_WINDOW, env_path, env_string, home_dir, now_ms, number,
    percent, request_json,
};

const CN_API_BASE: &str = "https://copilot.tencent.com";
const INTL_API_BASE: &str = "https://www.codebuddy.ai";
const CLIENT_VERSION: &str = "5.13.2";
const AUTH_FILES: &[&str] = &[
    "Tencent-Cloud.coding-copilot.info",
    "workbuddy-desktop.info",
    "workbuddy-desktop-ai.info",
];
const PLAN_CODES: &[&str] = &[
    "TCACA_code_002_AkiJS3ZHF5",
    "TCACA_code_005_maRGyrHhw1",
    "TCACA_code_003_FAnt7lcmRT",
    "TCACA_code_023_4xbGhMrE6q",
    "TCACA_code_026_BaESVICNoi",
    "TCACA_code_027_0FCGVA6Sa",
    "TCACA_code_043_6oIkxT7Z0S",
    "TCACA_code_035_ArVxJcGDsm",
    "TCACA_code_039_KRcQj7wUat",
    "TCACA_code_040_mi9rCYg46x",
];
const FREE_MONTH_CODE: &str = "TCACA_code_008_cfWoLwvjU4";

struct Auth {
    access: String,
    uid: String,
    domain: String,
    account: Option<String>,
}

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let auth = match read_auth() {
        Ok(auth) => auth,
        Err(error) => return ProviderQuota::error(ProviderKind::CodeBuddy, error),
    };
    configured();
    let base = env_string("NSH_PENO_CODEBUDDY_API")
        .map(|value| value.trim_end_matches('/').to_owned())
        .unwrap_or_else(|| api_base_for_domain(&auth.domain));
    fetch_with_auth(&base, &auth, now_ms(), proxy)
}

#[cfg(test)]
fn fetch_from(api_base: &str, auth_path: &Path, now_ms: u64) -> ProviderQuota {
    let auth = match read_auth_file(auth_path) {
        Ok(auth) => auth,
        Err(error) => return ProviderQuota::error(ProviderKind::CodeBuddy, error),
    };
    fetch_with_auth(api_base, &auth, now_ms, None)
}

fn fetch_with_auth(
    api_base: &str,
    auth: &Auth,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
) -> ProviderQuota {
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/billing/meter/get-user-resource-summary");
    let domain = if auth.domain.is_empty() {
        host_of(base)
    } else {
        auth.domain.clone()
    };
    let headers = [
        ("Authorization", format!("Bearer {}", auth.access)),
        ("X-User-Id", auth.uid.clone()),
        ("X-Domain", domain),
        ("X-Product", "SaaS".to_owned()),
        ("X-IDE-Type", "WorkBuddy".to_owned()),
        ("User-Agent", format!("WorkBuddy/{CLIENT_VERSION}")),
        ("Accept-Language", "zh".to_owned()),
    ];
    let body = match request_json("POST", &url, &headers, Some("{}"), proxy) {
        Ok(body) => body,
        Err(error) => return error_quota(auth, error),
    };
    match parse_envelope(&body, auth, now_ms) {
        Ok(quota) => quota,
        Err(error) => error_quota(auth, error),
    }
}

fn parse_envelope(value: &Value, auth: &Auth, now_ms: u64) -> Result<ProviderQuota, QuotaError> {
    let object = value.as_object().ok_or(QuotaError::InvalidResponse)?;
    let code = number(object.get("code")).unwrap_or(0.0);
    if code != 0.0 {
        if code == 401.0 || code == 403.0 {
            return Err(QuotaError::Unauthorized);
        }
        return Err(QuotaError::InvalidResponse);
    }
    let data = object
        .get("data")
        .and_then(Value::as_object)
        .ok_or(QuotaError::InvalidResponse)?;
    parse_summary(data, auth, now_ms)
}

fn parse_summary(
    summary: &serde_json::Map<String, Value>,
    auth: &Auth,
    now_ms: u64,
) -> Result<ProviderQuota, QuotaError> {
    let plan = text(summary.get("SubscriptionPackageName"))
        .map(str::to_owned)
        .or_else(|| {
            summary
                .get("IsPaidUser")
                .and_then(Value::as_bool)
                .map(|paid| if paid { "Pro" } else { "Free plan" }.to_owned())
        });
    let subscription_code = text(summary.get("SubscriptionPackageCode")).unwrap_or("");
    let groups: Vec<&Value> = summary
        .get("CreditGroups")
        .and_then(Value::as_array)
        .map(|groups| groups.iter().collect())
        .unwrap_or_default();
    let groups: Vec<&Value> = groups
        .into_iter()
        .filter(|group| has_capacity(group, "CycleTotalCapacity"))
        .collect();
    let packages: Vec<&Value> = summary
        .get("Packages")
        .and_then(Value::as_array)
        .map(|packages| packages.iter().collect())
        .unwrap_or_default();

    let mut plan_total = 0.0;
    let mut plan_used = 0.0;
    let mut extra_total = 0.0;
    let mut extra_used = 0.0;
    let mut prepaid = 0.0;
    let mut prepaid_bags = 0usize;

    if !groups.is_empty() {
        for group in &groups {
            let total = capacity(group.get("CycleTotalCapacity"))?;
            let used = capacity(group.get("CycleUsedCapacity"))?;
            if group.get("Kind").and_then(Value::as_str) == Some("plan_base") {
                plan_total += total;
                plan_used += used;
            } else {
                extra_total += total;
                extra_used += used;
            }
        }
    } else {
        for package in &packages {
            if has_capacity(package, "CycleTotalCapacity") {
                let total = capacity(package.get("CycleTotalCapacity"))?;
                let used = capacity(package.get("CycleUsedCapacity"))?;
                let code = text(package.get("PackageCode")).unwrap_or("");
                let is_plan = !code.is_empty()
                    && (code == subscription_code
                        || PLAN_CODES.contains(&code)
                        || code == FREE_MONTH_CODE);
                if is_plan {
                    plan_total += total;
                    plan_used += used;
                } else {
                    extra_total += total;
                    extra_used += used;
                }
            }
        }
    }
    for package in &packages {
        if !has_capacity(package, "CycleTotalCapacity")
            && has_capacity(package, "CycleRemainCapacity")
        {
            prepaid += capacity(package.get("CycleRemainCapacity"))?;
            prepaid_bags += 1;
        }
    }

    let mut windows = Vec::new();
    if plan_total > 0.0 && extra_total > 0.0 {
        windows.push(credit_window(
            CREDITS_WINDOW,
            "Credits",
            plan_used,
            plan_total,
        ));
        windows.push(credit_window(
            EXTRA_CREDITS_WINDOW,
            "Extra credits",
            extra_used,
            extra_total,
        ));
        windows.push(credit_window(
            TOTAL_CREDITS_WINDOW,
            "Total credits",
            plan_used + extra_used,
            plan_total + extra_total,
        ));
    } else {
        let total = plan_total + extra_total;
        if total > 0.0 {
            windows.push(credit_window(
                CREDITS_WINDOW,
                "Credits",
                plan_used + extra_used,
                total,
            ));
        }
    }
    let total = plan_total + extra_total;
    if prepaid_bags > 0 && (total == 0.0 || prepaid > 0.0) {
        windows.push(QuotaWindow {
            id: PREPAID_CREDITS_WINDOW.to_owned(),
            label: Some("Prepaid credits".to_owned()),
            used_percent: None,
            used: None,
            limit: None,
            remaining: Some(prepaid.max(0.0)),
            unit: Some("credits".to_owned()),
            resets_at_ms: None,
        });
    }

    Ok(ProviderQuota {
        provider: ProviderKind::CodeBuddy,
        account: auth.account.clone(),
        plan,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn credit_window(id: &str, label: &str, used: f64, total: f64) -> QuotaWindow {
    let used = used.max(0.0);
    let total = total.max(0.0);
    QuotaWindow {
        id: id.to_owned(),
        label: Some(label.to_owned()),
        used_percent: Some(percent(used, total)),
        used: Some(used),
        limit: Some(total),
        remaining: Some((total - used).max(0.0)),
        unit: Some("credits".to_owned()),
        resets_at_ms: None,
    }
}

fn read_auth() -> Result<Auth, QuotaError> {
    if let Some(path) = env_path("NSH_PENO_CODEBUDDY_AUTH") {
        return read_auth_file(&path);
    }
    let auth_dir = auth_dir().ok_or(QuotaError::NotSignedIn)?;
    for name in AUTH_FILES {
        let path = auth_dir.join(name);
        if let Ok(auth) = read_auth_file(&path) {
            return Ok(auth);
        }
    }
    Err(QuotaError::NotSignedIn)
}

fn read_auth_file(path: &Path) -> Result<Auth, QuotaError> {
    let value = crate::quota::read_json(path).ok_or(QuotaError::NotSignedIn)?;
    parse_auth(&value).ok_or(QuotaError::NotSignedIn)
}

fn parse_auth(value: &Value) -> Option<Auth> {
    let object = value.as_object()?;
    if let Some(auth) = object.get("auth").and_then(Value::as_object) {
        let access = plain_text(auth.get("accessToken"))?;
        let account = object.get("account").and_then(Value::as_object);
        let uid = account
            .and_then(|account| plain_text(account.get("uid")))
            .unwrap_or_default()
            .to_owned();
        let mut nickname = account
            .and_then(|account| plain_text(account.get("nickname")))
            .map(str::to_owned);
        if nickname.is_none() {
            nickname = object
                .get("accounts")
                .and_then(Value::as_array)
                .and_then(|accounts| {
                    accounts.iter().find_map(|entry| {
                        let entry = entry.as_object()?;
                        let entry_uid = plain_text(entry.get("uid")).unwrap_or("");
                        (uid.is_empty() || entry_uid == uid.as_str())
                            .then(|| plain_text(entry.get("nickname")).map(str::to_owned))
                            .flatten()
                    })
                });
        }
        let domain = plain_text(auth.get("domain"))
            .map(str::to_owned)
            .unwrap_or_default();
        return Some(Auth {
            access: access.to_owned(),
            uid,
            domain,
            account: nickname,
        });
    }
    let access = object
        .get("access")
        .or_else(|| object.get("accessToken"))
        .or_else(|| object.get("access_token"))
        .and_then(|value| plain_text(Some(value)))?;
    let uid = plain_text(object.get("uid"))
        .map(str::to_owned)
        .unwrap_or_default();
    let nickname = object
        .get("nickname")
        .or_else(|| object.get("accountId"))
        .and_then(|value| plain_text(Some(value)))
        .map(str::to_owned);
    let domain = plain_text(object.get("domain"))
        .map(str::to_owned)
        .unwrap_or_default();
    Some(Auth {
        access: access.to_owned(),
        uid,
        domain,
        account: nickname,
    })
}

fn plain_text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn has_capacity(value: &Value, field: &str) -> bool {
    value
        .get(field)
        .is_some_and(|value| !value.is_null() && value.as_str() != Some(""))
}

fn capacity(value: Option<&Value>) -> Result<f64, QuotaError> {
    match value {
        None | Some(Value::Null) => Ok(0.0),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(0.0),
        Some(value) => number(Some(value))
            .filter(|number| *number >= 0.0)
            .ok_or(QuotaError::InvalidResponse),
    }
}

fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn auth_dir() -> Option<PathBuf> {
    let home = home_dir()?;
    #[cfg(target_os = "macos")]
    let base = home
        .join("Library")
        .join("Application Support")
        .join("CodeBuddyExtension");
    #[cfg(target_os = "windows")]
    let base = home
        .join("AppData")
        .join("Local")
        .join("CodeBuddyExtension");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = home.join(".local").join("share").join("CodeBuddyExtension");
    Some(base.join("Data").join("Public").join("auth"))
}

fn api_base_for_domain(domain: &str) -> String {
    let domain = domain.trim().to_ascii_lowercase();
    if domain.is_empty()
        || matches!(
            domain.as_str(),
            "www.codebuddy.cn"
                | "codebuddy.cn"
                | "copilot.tencent.com"
                | "tencent.sso.copilot.tencent.com"
                | "tencent.sso.codebuddy.cn"
        )
    {
        return CN_API_BASE.to_owned();
    }
    if matches!(domain.as_str(), "www.codebuddy.ai" | "codebuddy.ai") {
        return INTL_API_BASE.to_owned();
    }
    if domain.ends_with(".sso.copilot.tencent.com")
        || domain.ends_with(".copilot.qq.com")
        || domain.ends_with(".sso.codebuddy.cn")
    {
        return format!("https://{domain}");
    }
    CN_API_BASE.to_owned()
}

fn host_of(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_owned()
}

fn error_quota(auth: &Auth, error: QuotaError) -> ProviderQuota {
    let mut quota = ProviderQuota::error(ProviderKind::CodeBuddy, error);
    quota.account = auth.account.clone();
    quota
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
            std::env::temp_dir().join(format!("peno-codebuddy-quota-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Tencent-Cloud.coding-copilot.info");
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    fn desktop_auth() -> Value {
        json!({
            "account": {
                "uid": "user-1",
                "nickname": "isa",
                "type": "personal"
            },
            "auth": {
                "accessToken": "codebuddy-token",
                "domain": "www.codebuddy.cn",
                "expiresAt": 1_800_000_000_000u64
            }
        })
    }

    fn summary_fixture() -> Value {
        json!({
            "code": 0,
            "msg": "OK",
            "data": {
                "IsPaidUser": false,
                "SubscriptionPackageCode": "",
                "SubscriptionPackageName": "体验版",
                "TotalCredits": "2439.08000975",
                "CreditGroups": [
                    {"Kind": "plan_base", "CycleTotalCapacity": "500", "CycleUsedCapacity": "199.48000018"},
                    {"Kind": "benefit", "CycleTotalCapacity": "6953", "CycleUsedCapacity": "4814.43999043"},
                    {"Kind": "addon", "CycleTotalCapacity": null, "CycleUsedCapacity": null}
                ],
                "Packages": [
                    {"PackageCode": "TCACA_code_007_nzdH5h4Nl0", "CycleTotalCapacity": "6953", "CycleUsedCapacity": "4814.43999043", "CycleRemainCapacity": "2138.56000957"},
                    {"PackageCode": "prepaid", "CycleRemainCapacity": "100"}
                ]
            }
        })
    }

    #[test]
    fn fetch_reads_plain_desktop_auth_and_parses_credit_groups() {
        let auth = temp_auth("ok", desktop_auth());
        let server = MockServer::spawn(|_| MockResponse::ok(summary_fixture()));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.account.as_deref(), Some("isa"));
        assert_eq!(quota.plan.as_deref(), Some("体验版"));
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert_eq!(quota.windows.len(), 4, "{:?}", quota.windows);

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/billing/meter/get-user-resource-summary");
        assert_eq!(requests[0].body, "{}");
        assert_eq!(
            requests[0].headers.get("authorization").map(String::as_str),
            Some("Bearer codebuddy-token")
        );
        assert_eq!(
            requests[0].headers.get("x-user-id").map(String::as_str),
            Some("user-1")
        );
        assert_eq!(
            requests[0].headers.get("x-domain").map(String::as_str),
            Some("www.codebuddy.cn")
        );
        assert_eq!(
            requests[0].headers.get("x-product").map(String::as_str),
            Some("SaaS")
        );
        assert_eq!(
            requests[0].headers.get("x-ide-type").map(String::as_str),
            Some("WorkBuddy")
        );
        assert_eq!(
            requests[0].headers.get("user-agent").map(String::as_str),
            Some("WorkBuddy/5.13.2")
        );
        assert_eq!(
            requests[0]
                .headers
                .get("accept-language")
                .map(String::as_str),
            Some("zh")
        );

        let credits = &quota.windows[0];
        assert_eq!(credits.id, CREDITS_WINDOW);
        assert_eq!(credits.used, Some(199.48000018));
        assert_eq!(credits.limit, Some(500.0));
        assert!((credits.used_percent.unwrap() - 39.896000036).abs() < 0.001);

        let extra = &quota.windows[1];
        assert_eq!(extra.id, EXTRA_CREDITS_WINDOW);
        assert_eq!(extra.used, Some(4814.43999043));
        assert_eq!(extra.limit, Some(6953.0));
        assert!((extra.used_percent.unwrap() - 69.2427118).abs() < 0.001);

        let total = &quota.windows[2];
        assert_eq!(total.id, TOTAL_CREDITS_WINDOW);
        assert_eq!(total.used, Some(5013.91999061));
        assert_eq!(total.limit, Some(7453.0));
        assert!((total.used_percent.unwrap() - 67.27388).abs() < 0.001);

        let prepaid = &quota.windows[3];
        assert_eq!(prepaid.id, PREPAID_CREDITS_WINDOW);
        assert_eq!(prepaid.remaining, Some(100.0));
        assert_eq!(prepaid.used_percent, None);
        assert_eq!(prepaid.limit, None);
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn fallback_packages_split_plan_and_extra_credits() {
        let auth = Auth {
            access: "token".to_owned(),
            uid: "u".to_owned(),
            domain: "www.codebuddy.cn".to_owned(),
            account: None,
        };
        let value = json!({
            "code": 0,
            "data": {
                "IsPaidUser": true,
                "SubscriptionPackageCode": "TCACA_code_003_FAnt7lcmRT",
                "Packages": [
                    {"PackageCode": "TCACA_code_003_FAnt7lcmRT", "CycleTotalCapacity": "100", "CycleUsedCapacity": "25"},
                    {"PackageCode": "TCACA_code_009_0XmEQc2xOf", "CycleTotalCapacity": "50", "CycleUsedCapacity": "10"}
                ]
            }
        });
        let quota = parse_envelope(&value, &auth, NOW).expect("quota");
        assert_eq!(quota.plan.as_deref(), Some("Pro"));
        assert_eq!(quota.windows.len(), 3, "{:?}", quota.windows);
        assert_eq!(quota.windows[0].id, CREDITS_WINDOW);
        assert_eq!(quota.windows[0].used_percent, Some(25.0));
        assert_eq!(quota.windows[1].id, EXTRA_CREDITS_WINDOW);
        assert_eq!(quota.windows[1].used_percent, Some(20.0));
        assert_eq!(quota.windows[2].id, TOTAL_CREDITS_WINDOW);
        assert!((quota.windows[2].used_percent.unwrap() - 23.333333).abs() < 0.001);
    }

    #[test]
    fn encrypted_or_missing_auth_is_signed_out() {
        let auth = temp_auth(
            "encrypted",
            json!({
                "account": {"uid": "u", "nickname": {"$wbEncrypted": 1}},
                "auth": {"accessToken": {"$wbEncrypted": 1}, "domain": "www.codebuddy.cn"}
            }),
        );
        let quota = fetch_from("http://127.0.0.1:9", &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
        assert!(quota.windows.is_empty());
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());

        let missing = std::env::temp_dir().join(format!(
            "peno-codebuddy-quota-missing-{}",
            std::process::id()
        ));
        let quota = fetch_from("http://127.0.0.1:9", &missing, NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
    }

    #[test]
    fn maps_envelope_and_http_errors() {
        let auth = temp_auth("errors", desktop_auth());
        let server =
            MockServer::spawn(|_| MockResponse::ok(json!({"code": 10085, "msg": "请求不合法"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::InvalidResponse));
        assert_eq!(quota.account.as_deref(), Some("isa"));

        let server = MockServer::spawn(|_| MockResponse::status(401, json!({"code": 401})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Unauthorized));

        let server = MockServer::spawn(|_| {
            MockResponse::status(429, json!({"code": 429})).header("Retry-After", "30")
        });
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(
            quota.error,
            Some(QuotaError::RateLimited {
                retry_after_ms: Some(30_000)
            })
        );
        assert_eq!(quota.retry_after_ms, Some(30_000));

        let server = MockServer::spawn(|_| MockResponse::status(503, json!({"error": "down"})));
        let quota = fetch_from(&server.base, &auth, NOW);
        assert_eq!(quota.error, Some(QuotaError::Http { status: 503 }));
        let _ = std::fs::remove_dir_all(auth.parent().unwrap());
    }

    #[test]
    fn chooses_endpoint_by_auth_domain() {
        assert_eq!(api_base_for_domain("www.codebuddy.cn"), CN_API_BASE);
        assert_eq!(api_base_for_domain("www.codebuddy.ai"), INTL_API_BASE);
        assert_eq!(
            api_base_for_domain("acme.sso.codebuddy.cn"),
            "https://acme.sso.codebuddy.cn"
        );
        assert_eq!(api_base_for_domain(""), CN_API_BASE);
    }
}
