//! Read Antigravity quota groups from the `agy usage --output-format json` report.

use std::time::Duration;

use serde_json::Value;

use crate::agent::provider::ProviderKind;
use crate::proxy::ProxyConfig;
use crate::quota::{
    ProviderQuota, QuotaError, QuotaStatus, QuotaWindow, env_path, env_string, home_dir,
    run_process_with_env, timestamp_ms,
};

const USAGE_ARGS: &[&str] = &["usage", "--output-format", "json"];
const USAGE_TIMEOUT: Duration = Duration::from_secs(15);

pub fn fetch(proxy: Option<&ProxyConfig>) -> ProviderQuota {
    fetch_reporting(proxy, || {})
}

pub(crate) fn fetch_reporting(
    proxy: Option<&ProxyConfig>,
    configured: impl FnOnce(),
) -> ProviderQuota {
    let has_token = has_local_token();
    if has_token {
        configured();
    } else if env_path("NSH_PENO_HOME").is_some() && env_string("NSH_ANTIGRAVITY_BIN").is_none() {
        return ProviderQuota::error(ProviderKind::Antigravity, QuotaError::NotSignedIn);
    }
    // The CLI can also resolve accounts from its own credential store.
    let program = crate::agent::detect::detected_path(ProviderKind::Antigravity)
        .unwrap_or_else(|| crate::agent::antigravity::program().into());
    fetch_with_proxy(
        &program.to_string_lossy(),
        crate::quota::now_ms(),
        proxy,
        has_token,
    )
}

#[cfg(test)]
pub(crate) fn fetch_with(program: &str, now_ms: u64) -> ProviderQuota {
    fetch_with_proxy(program, now_ms, None, false)
}

fn fetch_with_proxy(
    program: &str,
    now_ms: u64,
    proxy: Option<&ProxyConfig>,
    has_token: bool,
) -> ProviderQuota {
    let env = proxy.map(ProxyConfig::env_pairs).unwrap_or_default();
    let output = run_process_with_env(program, USAGE_ARGS, USAGE_TIMEOUT, &env);
    if output.timed_out {
        return ProviderQuota::error(ProviderKind::Antigravity, QuotaError::Timeout);
    }
    if output.not_found && !has_token {
        return ProviderQuota::error(ProviderKind::Antigravity, QuotaError::NotSignedIn);
    }
    if output.failed {
        return ProviderQuota::error(ProviderKind::Antigravity, QuotaError::Network);
    }
    match parse_usage_output(&output.stdout, &output.stderr, now_ms) {
        Ok(quota) => quota,
        Err(error) => ProviderQuota::error(ProviderKind::Antigravity, error),
    }
}

pub(crate) fn parse_usage_output(
    stdout: &str,
    stderr: &str,
    now_ms: u64,
) -> Result<ProviderQuota, QuotaError> {
    let stdout = stdout.trim();
    if stdout.is_empty() {
        return Err(if is_signed_out(stderr) {
            QuotaError::NotSignedIn
        } else {
            QuotaError::InvalidResponse
        });
    }
    let value: Value = match serde_json::from_str(stdout) {
        Ok(value) => value,
        Err(_) => {
            return Err(if is_signed_out(stdout) || is_signed_out(stderr) {
                QuotaError::NotSignedIn
            } else {
                QuotaError::InvalidResponse
            });
        }
    };
    parse_report(&value, now_ms)
}

fn parse_report(value: &Value, now_ms: u64) -> Result<ProviderQuota, QuotaError> {
    let status = value.get("status").and_then(Value::as_str);
    let command = value.get("command");
    let command_name = command
        .and_then(|command| command.get("name"))
        .and_then(Value::as_str);
    if status != Some("SUCCESS") || command_name != Some("usage") {
        let message = [
            value.get("error").and_then(Value::as_str),
            value.get("response").and_then(Value::as_str),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        return Err(if is_signed_out(&message) {
            QuotaError::NotSignedIn
        } else {
            QuotaError::InvalidResponse
        });
    }
    let groups = command
        .and_then(|command| command.get("data"))
        .and_then(|data| data.get("groups"))
        .and_then(Value::as_array)
        .map(|groups| groups.as_slice())
        .unwrap_or(&[]);
    let mut windows: Vec<QuotaWindow> = Vec::new();
    for group in groups {
        let Some(group) = group.as_object() else {
            continue;
        };
        let group_name = text_field(group, "displayName", "display_name")
            .or_else(|| text_field(group, "name", "name"))
            .unwrap_or("Quota");
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        for bucket in buckets {
            let Some(bucket) = bucket.as_object() else {
                continue;
            };
            if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let bucket_id = text_field(bucket, "bucketId", "bucket_id")
                .or_else(|| text_field(bucket, "id", "id"));
            let Some(bucket_id) = bucket_id else {
                continue;
            };
            let Some(remaining) = remaining_fraction(bucket) else {
                continue;
            };
            let bucket_label = text_field(bucket, "displayName", "display_name")
                .or_else(|| text_field(bucket, "name", "name"))
                .or_else(|| text_field(bucket, "window", "window"))
                .unwrap_or(bucket_id);
            let mut id = slug(&format!("{group_name}_{bucket_id}"));
            let mut suffix = 2usize;
            while windows.iter().any(|window| window.id == id) {
                id = format!("{}_{suffix}", slug(&format!("{group_name}_{bucket_id}")));
                suffix += 1;
            }
            let label = if group_name.is_empty() || group_name == "Quota" {
                bucket_label.to_owned()
            } else {
                format!("{group_name} · {bucket_label}")
            };
            windows.push(QuotaWindow {
                id,
                label: Some(label),
                used_percent: Some(((1.0 - remaining) * 100.0).clamp(0.0, 100.0)),
                used: None,
                limit: None,
                remaining: None,
                unit: None,
                resets_at_ms: timestamp_ms(
                    bucket.get("resetTime").or_else(|| bucket.get("reset_time")),
                ),
            });
        }
    }
    if windows.is_empty() {
        return Err(QuotaError::InvalidResponse);
    }
    Ok(ProviderQuota {
        provider: ProviderKind::Antigravity,
        account: None,
        plan: None,
        status: QuotaStatus::Ready,
        windows,
        error: None,
        updated_at_ms: Some(now_ms),
        retry_after_ms: None,
    })
}

fn remaining_fraction(bucket: &serde_json::Map<String, Value>) -> Option<f64> {
    let remaining = bucket.get("remaining").and_then(Value::as_object);
    let value = bucket
        .get("remainingFraction")
        .or_else(|| bucket.get("remaining_fraction"))
        .or_else(|| remaining.and_then(|value| value.get("remainingFraction")))
        .or_else(|| remaining.and_then(|value| value.get("remaining_fraction")))
        .or_else(|| {
            remaining.and_then(|value| {
                (value.get("case").and_then(Value::as_str) == Some("remainingFraction"))
                    .then(|| value.get("value"))
                    .flatten()
            })
        })?;
    let fraction = value.as_f64()?;
    (fraction.is_finite() && (0.0..=1.0).contains(&fraction)).then_some(fraction)
}

fn text_field<'a>(
    object: &'a serde_json::Map<String, Value>,
    camel: &str,
    snake: &str,
) -> Option<&'a str> {
    object
        .get(camel)
        .or_else(|| object.get(snake))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut separator = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            separator = false;
        } else if !separator && !out.is_empty() {
            out.push('_');
            separator = true;
        }
    }
    let out = out.trim_end_matches('_').to_owned();
    if out.is_empty() {
        "bucket".to_owned()
    } else {
        out
    }
}

fn is_signed_out(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "please sign in",
        "not signed in",
        "not logged in",
        "sign in to view",
        "sign in again",
        "please log in",
        "authentication required",
        "login required",
        "unauthenticated",
        "invalid_grant",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn has_local_token() -> bool {
    home_dir().is_some_and(|home| {
        let dir = home.join(".gemini").join("antigravity-cli");
        ["antigravity-oauth-token", "antigravity-oauth-token-unified"]
            .iter()
            .any(|name| {
                dir.join(name)
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0)
            })
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::quota::{QuotaError, QuotaStatus};

    const NOW: u64 = 1_795_000_000_000;

    fn report_fixture() -> Value {
        json!({
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "displayName": "Gemini Models",
                            "buckets": [
                                {
                                    "bucketId": "gemini-5h",
                                    "displayName": "Session",
                                    "window": "5h",
                                    "remainingFraction": 0.6,
                                    "resetTime": "2026-12-25T15:00:00Z"
                                },
                                {
                                    "bucketId": "gemini-weekly",
                                    "displayName": "Weekly",
                                    "window": "weekly",
                                    "remainingFraction": 0.2,
                                    "resetTime": 1_800_000_000u64
                                },
                                {
                                    "bucketId": "disabled",
                                    "remainingFraction": 0.0,
                                    "disabled": true
                                }
                            ]
                        },
                        {
                            "displayName": "Claude & GPT",
                            "buckets": [{
                                "bucketId": "claude-5h",
                                "displayName": "Session",
                                "remaining": {"remainingFraction": 0.9}
                            }]
                        }
                    ]
                }
            }
        })
    }

    #[test]
    fn parses_antigravity_usage_groups() {
        let quota = parse_usage_output(&report_fixture().to_string(), "", NOW).expect("quota");
        assert_eq!(quota.status, QuotaStatus::Ready);
        assert_eq!(quota.updated_at_ms, Some(NOW));
        assert_eq!(quota.windows.len(), 3, "{:?}", quota.windows);

        let first = &quota.windows[0];
        assert_eq!(first.id, "gemini_models_gemini_5h");
        assert_eq!(first.label.as_deref(), Some("Gemini Models · Session"));
        assert!((first.used_percent.unwrap() - 40.0).abs() < 0.001);
        assert_eq!(first.resets_at_ms, Some(1_798_210_800_000));

        let second = &quota.windows[1];
        assert_eq!(second.id, "gemini_models_gemini_weekly");
        assert_eq!(second.label.as_deref(), Some("Gemini Models · Weekly"));
        assert!((second.used_percent.unwrap() - 80.0).abs() < 0.001);
        assert_eq!(second.resets_at_ms, Some(1_800_000_000_000));

        let third = &quota.windows[2];
        assert_eq!(third.id, "claude_gpt_claude_5h");
        assert_eq!(third.label.as_deref(), Some("Claude & GPT · Session"));
        assert!((third.used_percent.unwrap() - 10.0).abs() < 0.001);
    }

    #[test]
    fn signed_out_outputs_and_empty_reports_are_errors() {
        let error = parse_usage_output(
            "",
            "Error: Please sign in to view account usage. Launch the CLI without arguments to sign in.",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error, QuotaError::NotSignedIn);

        let error = parse_usage_output(
            &json!({
                "status": "ERROR",
                "error": "Please sign in to view account usage."
            })
            .to_string(),
            "",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error, QuotaError::NotSignedIn);

        let error = parse_usage_output(
            &json!({"status": "ERROR", "error": "connection reset"}).to_string(),
            "",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error, QuotaError::InvalidResponse);

        let error = parse_usage_output(
            &json!({
                "status": "SUCCESS",
                "command": {"name": "usage", "data": {"groups": [{"buckets": []}]}}
            })
            .to_string(),
            "",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error, QuotaError::InvalidResponse);
    }

    #[test]
    fn missing_cli_is_not_signed_in() {
        let quota = fetch_with("/nonexistent/peno-agy-missing", NOW);
        assert_eq!(quota.error, Some(QuotaError::NotSignedIn));
        let configured = fetch_with_proxy("/nonexistent/peno-agy-missing", NOW, None, true);
        assert_eq!(configured.error, Some(QuotaError::Network));
    }

    #[cfg(unix)]
    #[test]
    fn fetches_report_from_cli_program() {
        use std::os::unix::fs::PermissionsExt;

        let dir =
            std::env::temp_dir().join(format!("peno-antigravity-quota-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-agy");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ncat <<'EOF'\n{}\nEOF\n", report_fixture()),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();

        let quota = fetch_with(&script.to_string_lossy(), NOW);
        assert_eq!(quota.status, QuotaStatus::Ready, "{quota:?}");
        assert_eq!(quota.windows.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
