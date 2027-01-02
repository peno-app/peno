//! Home usage carousel and per-provider detail sheet state for TSX.
//!
//! Rust owns quota discovery, refresh timeouts and all localized labels; TSX
//! renders the horizontal chip strip and the detail sheet.

use super::*;
use crate::chat::usage as quota;
use crate::i18n;
use probe::app::{QuotaError, QuotaStatus, QuotaWindow};

fn status_name(status: QuotaStatus) -> &'static str {
    match status {
        QuotaStatus::Ready => "ready",
        QuotaStatus::Loading => "loading",
        QuotaStatus::Error => "error",
    }
}

fn reading_value(quota: &probe::app::ProviderQuota) -> (String, Option<u8>) {
    match quota::chip_reading(quota) {
        Some(crate::chat::usage::Reading::Percent(pct)) => (format!("{pct}%"), Some(pct)),
        Some(crate::chat::usage::Reading::Balance(amount)) => (amount, None),
        None => ("—".to_owned(), None),
    }
}

fn chip_view(quota: &probe::app::ProviderQuota) -> UsageChipView {
    let provider = quota.provider.clone();
    let name = i18n::provider_display_name(&provider);
    let (reading, percent) = reading_value(quota);
    let percent = percent.map(u32::from);
    let mut parts = vec![name.to_owned()];
    if reading != "—" {
        parts.push(reading.clone());
    }
    match quota.status {
        QuotaStatus::Loading => parts.push(i18n::usage_loading_chip().to_owned()),
        QuotaStatus::Error => parts.push(i18n::usage_error_detail(&name, quota.error.as_ref())),
        QuotaStatus::Ready => {}
    }
    UsageChipView {
        test_id: format!("usage-chip-{provider}"),
        provider: provider.clone(),
        short_name: i18n::provider_short_name(&provider).to_owned(),
        display_name: name.to_owned(),
        label: parts.join(" · "),
        hint: i18n::usage_title().to_owned(),
        reading,
        percent,
        status: status_name(quota.status).to_owned(),
        busy: quota.status == QuotaStatus::Loading,
        error: quota.status == QuotaStatus::Error,
        icon_markup: peno_provider_icons::svg(&provider).map(str::to_owned),
    }
}

fn window_view(provider: &str, window: &QuotaWindow, clock: u64) -> UsageWindowView {
    let label = i18n::usage_window_label(&window.id, window.label.as_deref());
    let percent = quota::percent(window);
    let value = percent
        .map(|v| format!("{v}%"))
        .or_else(|| quota::window_amount(window))
        .unwrap_or_else(|| "—".to_owned());
    UsageWindowView {
        test_id: format!("usage-window-{provider}-{}", window.id),
        label: label.clone(),
        value,
        percent: percent.map(u32::from),
        reset_label: i18n::usage_reset(clock, window.resets_at_ms).unwrap_or_default(),
        progress_label: quota::percent(window)
            .map(|v| format!("{}: {}", label, i18n::usage_percent_text(v)))
            .unwrap_or_default(),
    }
}

fn detail_view(quota: &probe::app::ProviderQuota, clock: u64, pending: bool) -> UsageDetailView {
    let provider = quota.provider.clone();
    let name = i18n::provider_display_name(&provider);
    let updated = quota.updated_at_ms.map(|time| {
        let age = clock.saturating_sub(time) / 1000;
        format!(
            "{} {}",
            i18n::usage_updated_label(),
            i18n::usage_ago_label(age)
        )
    });
    let metadata = [quota.plan.clone().filter(|s| !s.is_empty()), updated]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ");
    let loading = quota.status == QuotaStatus::Loading;
    let error = quota.status == QuotaStatus::Error;
    let refresh_label = match quota.status {
        QuotaStatus::Loading => tr("Refreshing…", "正在刷新…"),
        QuotaStatus::Error => tr("Retry", "重试"),
        QuotaStatus::Ready => tr("Refresh usage", "刷新用量"),
    };
    let error_label =
        if matches!(quota.error, Some(QuotaError::Timeout)) && !quota.windows.is_empty() {
            i18n::usage_refresh_timeout().to_owned()
        } else {
            i18n::usage_error_detail(&name, quota.error.as_ref())
        };
    let empty_label = match quota.status {
        QuotaStatus::Loading => tr("Loading usage…", "正在读取用量…"),
        _ => tr(
            "No usage limits reported for this plan.",
            "此套餐未返回用量限额。",
        ),
    };
    UsageDetailView {
        test_id: format!("usage-detail-{provider}"),
        provider: provider.clone(),
        name,
        icon_markup: peno_provider_icons::svg(&provider).map(str::to_owned),
        metadata,
        account: quota.account.clone().unwrap_or_default(),
        windows: quota
            .windows
            .iter()
            .map(|w| window_view(&provider, w, clock))
            .collect(),
        empty_label: empty_label.to_owned(),
        error_label,
        error_test_id: format!("usage-error-{provider}"),
        has_error: error,
        refresh_test_id: format!("usage-refresh-{provider}"),
        refresh_detail_test_id: format!("usage-refresh-detail-{provider}"),
        retry_test_id: format!("usage-retry-{provider}"),
        refresh_label: refresh_label.to_owned(),
        refresh_busy: loading || pending,
        refresh_error: error,
    }
}

/// One usage chip in the Home carousel.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageChipView {
    pub test_id: String,
    pub provider: String,
    pub short_name: String,
    pub display_name: String,
    pub label: String,
    pub hint: String,
    pub reading: String,
    pub percent: Option<u32>,
    pub status: String,
    pub busy: bool,
    pub error: bool,
    pub icon_markup: Option<String>,
}

/// One quota window row in the detail sheet.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageWindowView {
    pub test_id: String,
    pub label: String,
    pub value: String,
    pub percent: Option<u32>,
    pub reset_label: String,
    pub progress_label: String,
}

/// The selected provider's usage details.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageDetailView {
    pub test_id: String,
    pub provider: String,
    pub name: String,
    pub icon_markup: Option<String>,
    pub metadata: String,
    pub account: String,
    pub windows: Vec<UsageWindowView>,
    pub empty_label: String,
    pub error_label: String,
    pub error_test_id: String,
    pub has_error: bool,
    pub refresh_test_id: String,
    pub refresh_detail_test_id: String,
    pub retry_test_id: String,
    pub refresh_label: String,
    pub refresh_busy: bool,
    pub refresh_error: bool,
}

/// The Home usage carousel and detail sheet state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageState {
    pub chips: Vec<UsageChipView>,
    pub refresh_all_enabled: bool,
    pub refresh_all_busy: bool,
    pub title: String,
    pub refresh_all_label: String,
    pub close_label: String,
    pub detail_open: bool,
    pub detail: Option<UsageDetailView>,
    pub unavailable_label: String,
}

pub(in super::super) fn state(chat: Chat) -> UsageState {
    let clock = chat.usage_clock.get();
    let pending = chat.pending.get();
    let quotas = chat.visible_quotas.get();
    let chips = quotas.iter().map(chip_view).collect();
    let refresh_all_busy = quotas.iter().any(|q| q.status == QuotaStatus::Loading) || pending;
    let detail_open = chat.usage_sheet.get().is_some();
    let detail = chat.usage_sheet.get().and_then(|provider| {
        quotas
            .iter()
            .find(|q| q.provider == provider)
            .map(|q| detail_view(q, clock, pending))
    });
    UsageState {
        chips,
        refresh_all_enabled: !refresh_all_busy,
        refresh_all_busy,
        title: i18n::usage_title().to_owned(),
        refresh_all_label: i18n::usage_refresh_all().to_owned(),
        close_label: tr("Close", "关闭").to_owned(),
        detail_open,
        detail,
        unavailable_label: tr("Usage unavailable", "用量不可用").to_owned(),
    }
}

/// Home usage carousel and detail commands.
#[module]
pub struct Usage;

#[module]
impl Usage {
    /// The live usage state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<UsageState> {
        let chat = chat();
        computed(move || {
            let _ = chat.visible_quotas.get();
            let _ = chat.usage_sheet.get();
            let _ = chat.pending.get();
            let _ = chat.usage_clock.get();
            state(chat)
        })
    }

    /// Refreshes every provider's quota.
    pub fn refresh_all(_cx: &mut ModuleCx) {
        chat().refresh_quotas(None);
    }

    /// Refreshes one provider's quota.
    pub fn refresh_provider(provider: String, _cx: &mut ModuleCx) {
        chat().refresh_quotas(Some(provider));
    }

    /// Opens the detail sheet for a provider.
    pub fn open_detail(provider: String, _cx: &mut ModuleCx) {
        let chat = chat();
        dismiss_keyboard();
        chat.usage_clock.set(quota::now_ms());
        chat.usage_sheet.set(Some(provider));
    }

    /// Closes the detail sheet.
    pub fn close_detail(_cx: &mut ModuleCx) {
        chat().usage_sheet.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::{Headless, windowed_root};
    use probe::app::ProviderQuota;

    #[component]
    fn Fixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.quotas.set(vec![ProviderQuota {
            provider: "claude".into(),
            account: Some("dev@example.com".into()),
            plan: Some("Max 5x".into()),
            status: QuotaStatus::Ready,
            windows: vec![QuotaWindow {
                id: "five_hour".into(),
                label: None,
                used_percent: Some(74.0),
                used: None,
                limit: None,
                remaining: None,
                unit: None,
                resets_at_ms: Some(quota::now_ms() + 3_600_000),
            }],
            error: None,
            updated_at_ms: Some(quota::now_ms()),
            retry_after_ms: None,
        }]);
        let chips = state(chat).chips;
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].test_id, "usage-chip-claude");
        assert_eq!(chips[0].reading, "74%");
        assert_eq!(chips[0].percent, Some(74));
        chat.usage_sheet.set(Some("claude".into()));
        let view = state(chat);
        assert!(view.detail_open);
        let detail = view.detail.unwrap();
        assert_eq!(detail.test_id, "usage-detail-claude");
        assert_eq!(detail.windows.len(), 1);
        assert_eq!(detail.windows[0].value, "74%");
        assert_eq!(detail.windows[0].percent, Some(74));
        assert_eq!(detail.refresh_test_id, "usage-refresh-claude");
        text("Usage bridge OK")
    }

    #[test]
    fn state_projects_chips_windows_and_detail_labels() {
        let mut app = Headless::start(EngineConfig::new(windowed_root::<Fixture>())).unwrap();
        app.wait_for("Usage bridge OK").unwrap();
    }
}
