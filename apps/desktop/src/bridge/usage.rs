//! Usage page state and commands: the quota windows of signed-in agents,
//! with every label already formatted.

use std::time::{SystemTime, UNIX_EPOCH};

use nsh_core::element::computed;
use nsh_core::prelude::*;
use peno_daemon_api::quota::{
    ADD_ON_CREDITS_WINDOW, CREDITS_WINDOW, EXTRA_CREDITS_WINDOW, FIVE_HOUR_WINDOW, MONTHLY_WINDOW,
    PREPAID_CREDITS_WINDOW, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow,
    SHARED_CREDITS_WINDOW, SUPPORTED_PROVIDERS, TOTAL_CREDITS_WINDOW, WEEKLY_WINDOW,
};

use super::store;
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::Store;
use crate::ui::provider_filter;

/// One limit of a provider.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageWindow {
    /// Stable window id.
    pub id: String,
    /// Limit name.
    pub label: String,
    /// Used share, 0..=100.
    pub used_percent: Option<f64>,
    /// `used_percent` rounded for display.
    pub percent: Option<u32>,
    /// Remaining amount with its unit.
    pub amount: Option<String>,
    /// Time until the reset.
    pub reset: String,
    /// `reset` with its "Resets in" label.
    pub reset_long: String,
}

/// One provider's usage.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageCard {
    /// Stable provider id.
    pub provider: String,
    /// Display name.
    pub name: String,
    /// Monochrome SVG mark.
    pub icon: String,
    /// Plan name.
    pub plan: Option<String>,
    /// Account and last update, joined for one line.
    pub account: Option<String>,
    /// A refresh is running.
    pub loading: bool,
    /// Why the last refresh failed.
    pub error: Option<String>,
    /// Limits reported by the provider.
    pub windows: Vec<UsageWindow>,
}

/// One provider that can report usage.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageProvider {
    /// Stable provider id.
    pub provider: String,
    /// Display name.
    pub name: String,
    /// Monochrome SVG mark.
    pub icon: String,
    /// Shown on the page.
    pub enabled: bool,
}

/// What the usage page shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageState {
    /// Cards for the provider picked in the sidebar, or all of them.
    pub cards: Vec<UsageCard>,
    /// The picked provider; empty for all.
    pub selected: String,
    /// No provider has reported yet.
    pub empty: bool,
    /// A refresh of anything is running.
    pub refreshing: bool,
    /// Every card is refreshing.
    pub refreshing_all: bool,
    /// The list of providers is being discovered.
    pub discovering: bool,
    /// When the shown cards were last updated.
    pub updated: String,
    /// Providers that can be shown.
    pub providers: Vec<UsageProvider>,
}

fn icon(provider: ProviderKind) -> String {
    peno_provider_icons::svg(provider.as_str())
        .expect("every ProviderKind has a bundled provider icon")
        .to_owned()
}

fn window_row(window: &QuotaWindow, now: u64) -> UsageWindow {
    let percent = window.used_percent.filter(|value| value.is_finite());
    UsageWindow {
        id: window.id.clone(),
        label: window_label(window),
        used_percent: percent,
        percent: percent.map(|value| u32::from(percent_int(value))),
        amount: amount_label(window),
        reset: reset_label(now, window.resets_at_ms, false),
        reset_long: reset_label(now, window.resets_at_ms, true),
    }
}

fn card(quota: &ProviderQuota, now: u64) -> UsageCard {
    let failed = quota.status == QuotaStatus::Error;
    let account = [
        quota.account.clone().filter(|value| !value.is_empty()),
        quota.updated_at_ms.map(updated_label),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let has_account = quota.account.is_some() || failed && quota.updated_at_ms.is_some();
    UsageCard {
        provider: quota.provider.as_str().to_owned(),
        name: quota.provider.display_name().to_owned(),
        icon: icon(quota.provider),
        plan: quota.plan.clone(),
        account: has_account.then_some(account),
        loading: quota.status == QuotaStatus::Loading,
        error: failed.then(|| error_message(quota.provider, quota.error.as_ref())),
        windows: quota.windows.iter().map(|w| window_row(w, now)).collect(),
    }
}

fn usage_state(store: Store) -> UsageState {
    // Relative times follow the store's clock.
    let _ = store.clock_signal().get();
    let now = now_unix_ms();
    let quotas = store.quotas_signal().get();
    let checking = store.quota_refreshing_signal().get();
    let refreshing = checking || quotas.iter().any(|q| q.status == QuotaStatus::Loading);
    let selected = provider_filter(store).get();
    let shown: Vec<&ProviderQuota> = quotas
        .iter()
        .filter(|q| selected.is_none_or(|provider| q.provider == provider))
        .collect();
    let enabled = store.quota_enabled_providers_signal().get();
    UsageState {
        cards: shown.iter().map(|q| card(q, now)).collect(),
        selected: selected.map_or_else(String::new, |p| p.as_str().to_owned()),
        empty: quotas.is_empty(),
        refreshing,
        refreshing_all: refreshing && quotas.iter().all(|q| q.status == QuotaStatus::Loading),
        discovering: checking,
        updated: shown
            .iter()
            .filter_map(|q| q.updated_at_ms)
            .max()
            .map(updated_label)
            .unwrap_or_default(),
        providers: SUPPORTED_PROVIDERS
            .iter()
            .map(|&provider| UsageProvider {
                provider: provider.as_str().to_owned(),
                name: provider.display_name().to_owned(),
                icon: icon(provider),
                enabled: enabled.contains(&provider),
            })
            .collect(),
    }
}

/// Usage page state and commands.
#[module]
pub struct Usage;

#[module]
impl Usage {
    /// The page's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<UsageState> {
        let store = store();
        computed(move || usage_state(store))
    }

    /// Refreshes every shown provider.
    pub fn refresh_all(_cx: &mut ModuleCx) {
        store().refresh_quotas();
    }

    /// Refreshes one provider.
    pub fn refresh(provider: String, _cx: &mut ModuleCx) {
        if let Some(provider) = ProviderKind::from_name(&provider) {
            store().refresh_provider_quota(provider);
        }
    }

    /// Shows or hides one provider.
    pub fn set_provider_enabled(provider: String, enabled: bool, _cx: &mut ModuleCx) {
        if let Some(provider) = ProviderKind::from_name(&provider) {
            store().set_quota_provider_enabled(provider, enabled);
        }
    }
}

fn updated_label(ms: u64) -> String {
    format!(
        "{} {}",
        tr("Updated", "更新于"),
        ago_label(now_unix_ms().saturating_sub(ms) / 1000)
    )
}

fn window_label(window: &QuotaWindow) -> String {
    match window.id.as_str() {
        FIVE_HOUR_WINDOW => tr("5-hour limit", "5 小时限额"),
        WEEKLY_WINDOW => tr("Weekly limit", "每周限额"),
        MONTHLY_WINDOW => tr("Monthly limit", "每月限额"),
        CREDITS_WINDOW => tr("Credits", "额度"),
        ADD_ON_CREDITS_WINDOW => tr("Add-on credits", "附加额度"),
        SHARED_CREDITS_WINDOW => tr("Shared credits", "共享额度"),
        TOTAL_CREDITS_WINDOW => tr("Total credits", "总额度"),
        EXTRA_CREDITS_WINDOW => tr("Extra credits", "额外额度"),
        PREPAID_CREDITS_WINDOW => tr("Prepaid credits", "预付费额度"),
        "extra_usage" => tr("Extra usage", "额外用量"),
        "fable_weekly" => tr("Fable weekly", "Fable 每周限额"),
        _ => window.label.clone().unwrap_or_else(|| window.id.clone()),
    }
}

fn amount_label(window: &QuotaWindow) -> Option<String> {
    let remaining = window.remaining?;
    let unit = window.unit.as_deref()?;
    if let Some(limit) = window.limit {
        return Some(match unit {
            "credits" => format!(
                "{} / {} credits",
                format_amount(remaining),
                format_amount(limit)
            ),
            "usd" => format!("${} / ${}", format_amount(remaining), format_amount(limit)),
            "cny" => format!("¥{} / ¥{}", format_amount(remaining), format_amount(limit)),
            other => format!(
                "{} / {} {other}",
                format_amount(remaining),
                format_amount(limit)
            ),
        });
    }
    Some(match unit {
        "credits" => format!("{} credits", format_amount(remaining)),
        "usd" => format!("${}", format_amount(remaining)),
        "cny" => format!("¥{}", format_amount(remaining)),
        "eur" => format!("€{}", format_amount(remaining)),
        other => format!(
            "{} {}",
            format_amount(remaining),
            other.to_ascii_uppercase()
        ),
    })
}

fn error_message(provider: ProviderKind, error: Option<&QuotaError>) -> String {
    let chinese = crate::i18n::chinese();
    let name = provider.display_name();
    match error {
        Some(QuotaError::NotSignedIn) => {
            if chinese {
                format!("本机尚未登录 {name}。请先使用 {name} CLI 登录，然后刷新。")
            } else {
                format!(
                    "{name} is not signed in on this machine. Sign in with the {name} CLI, then refresh."
                )
            }
        }
        Some(QuotaError::Unauthorized) => {
            if chinese {
                format!("{name} 拒绝了已保存的登录状态，请重新通过 CLI 登录后刷新。")
            } else {
                format!(
                    "{name} rejected the saved sign-in. Sign in again with the CLI, then refresh."
                )
            }
        }
        Some(QuotaError::NoSubscription) => {
            if chinese {
                format!("未找到此账号有效的 {name} 订阅。")
            } else {
                format!("No active {name} subscription was found for this account.")
            }
        }
        Some(QuotaError::UnsupportedPlan { plan_id }) => {
            if chinese {
                format!("暂不支持此 {name} 套餐（{plan_id}）。")
            } else {
                format!("This {name} plan ({plan_id}) isn't supported yet.")
            }
        }
        Some(QuotaError::RateLimited { .. }) => {
            if chinese {
                format!("{name} 暂时限制了用量查询，请稍后重试。")
            } else {
                format!("{name} is rate limiting usage checks. Try again shortly.")
            }
        }
        Some(QuotaError::Http { status }) => {
            if chinese {
                format!("{name} 返回错误（HTTP {status}），请稍后重试。")
            } else {
                format!("{name} returned an error (HTTP {status}). Try again later.")
            }
        }
        Some(QuotaError::Timeout) => tr(
            "Usage check timed out. Try again.",
            "用量查询超时，请重试。",
        )
        .to_owned(),
        Some(QuotaError::Network) => {
            if chinese {
                format!("无法连接 {name}，请检查网络后重试。")
            } else {
                format!("Couldn't reach {name}. Check your connection and try again.")
            }
        }
        Some(QuotaError::InvalidResponse) => {
            if chinese {
                format!("{name} 返回了无法识别的用量数据。")
            } else {
                format!("{name} returned an unexpected usage response.")
            }
        }
        None => tr("Couldn't refresh usage.", "无法刷新用量。").to_owned(),
    }
}

fn percent_int(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    value.round().clamp(0.0, 100.0) as u8
}

fn format_amount(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        return format!("{}", rounded.round() as i64);
    }
    let mut text = format!("{rounded:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn reset_label(now_ms: u64, resets_at_ms: Option<u64>, include_label: bool) -> String {
    let Some(reset) = resets_at_ms else {
        return String::new();
    };
    if reset <= now_ms {
        return tr("Resets soon", "即将重置");
    }
    let seconds = (reset - now_ms) / 1000;
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let span = if days > 0 {
        if crate::i18n::chinese() {
            format!("{days} 天 {hours} 小时")
        } else {
            format!("{days}d {hours}h")
        }
    } else if hours > 0 {
        if crate::i18n::chinese() {
            format!("{hours} 小时 {minutes} 分钟")
        } else {
            format!("{hours}h {minutes}m")
        }
    } else if crate::i18n::chinese() {
        format!("{} 分钟", minutes.max(1))
    } else {
        format!("{}m", minutes.max(1))
    };
    if include_label {
        format!("{} {span}", tr("Resets in", "距离重置"))
    } else {
        span
    }
}

fn ago_label(seconds: u64) -> String {
    if seconds < 60 {
        return tr("just now", "刚刚");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return if crate::i18n::chinese() {
            format!("{minutes} 分钟前")
        } else {
            format!("{minutes}m ago")
        };
    }
    let hours = minutes / 60;
    if hours < 24 {
        return if crate::i18n::chinese() {
            format!("{hours} 小时前")
        } else {
            format!("{hours}h ago")
        };
    }
    let days = hours / 24;
    if crate::i18n::chinese() {
        format!("{days} 天前")
    } else {
        format!("{days}d ago")
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
